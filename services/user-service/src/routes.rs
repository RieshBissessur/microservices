use chrono::Local;
use sqlx::mysql::MySqlPool;
use std::convert::Infallible;
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::Semaphore;
use uuid::Uuid;
use warp::{Filter, Rejection, Reply};

use crate::compare::secrets_equal;
use crate::db::{self as repo, UserRow};
use crate::models::*;
use crate::producer::Producer;
use crate::timing::{hash_blocking, with_floor};
use crate::{normalize, otp, password, session_key, version};

/// Response message for every rejected credential, session and OTP check.
pub const GENERIC_FAILURE: &str = "Request could not be processed";

const VERSION_MESSAGE: &str = "Please update application version";

/// Shared state handed to every handler.
#[derive(Clone)]
pub struct AppState {
    /// Database pool for every query.
    pub pool: MySqlPool,
    /// Lifetime of a password-reset OTP, in minutes.
    pub otp_ttl_minutes: i64,
    /// Lifetime of a login session, in minutes.
    pub session_ttl_minutes: i64,
    /// Minimum client version accepted at login.
    pub app_version: f32,
    /// Absent in tests; the outbox publisher needs it at runtime.
    pub producer: Option<Producer>,
    /// Minimum duration of each auth response.
    pub response_floor: Duration,
    /// Limits concurrent hashing work.
    pub hash_slots: Arc<Semaphore>,
    /// Time a request waits for a hashing slot before it is refused.
    pub hash_wait: Duration,
}

fn with_state(state: AppState) -> impl Filter<Extract = (AppState,), Error = Infallible> + Clone {
    warp::any().map(move || state.clone())
}

async fn handle_get_health() -> Result<impl Reply, Rejection> {
    Ok(warp::reply::with_status(
        warp::reply(),
        warp::http::StatusCode::OK,
    ))
}

async fn handle_custom_rejection(err: Rejection) -> std::result::Result<impl Reply, Infallible> {
    if let Some(custom_error) = err.find::<CustomRejection>() {
        let response = warp::reply::with_status(
            warp::reply::html(format!("Bad Request: {}", custom_error.0)),
            warp::http::StatusCode::BAD_REQUEST,
        );
        Ok(response)
    } else if err.find::<Busy>().is_some() {
        Ok(warp::reply::with_status(
            warp::reply::html("Service temporarily unavailable".to_string()),
            warp::http::StatusCode::SERVICE_UNAVAILABLE,
        ))
    } else {
        Ok(warp::reply::with_status(
            warp::reply::html("Internal Server Error".to_string()),
            warp::http::StatusCode::INTERNAL_SERVER_ERROR,
        ))
    }
}

fn is_duplicate_account(err: &sqlx::Error) -> bool {
    err.as_database_error()
        .is_some_and(|db| db.is_unique_violation())
}

async fn handle_register(
    user_data: RegisterUser,
    state: AppState,
) -> Result<impl Reply, Rejection> {
    let username = normalize::normalize(&user_data.username);
    let email = normalize::normalize(&user_data.email);

    // Hash before inserting.
    let password = user_data.password;
    let password_hash = hash_blocking(&state.hash_slots, state.hash_wait, move || {
        password::hash_password(&password)
    })
    .await?
    .map_err(internal)?;

    let guid = Uuid::new_v4().to_string();
    match repo::insert_user(&state.pool, &guid, &username, &email, &password_hash).await {
        Ok(_) => {}
        // A duplicate gets the same response as a new registration.
        Err(err) if is_duplicate_account(&err) => {
            tracing::debug!("registration collided with an existing account");
        }
        Err(err) => return Err(internal(err)),
    }

    Ok(warp::reply::json(&LoginResponse {
        session_key: String::new(),
        username,
    }))
}

async fn handle_login(login: LoginRequest, state: AppState) -> Result<impl Reply, Rejection> {
    // Check the client version before looking up the account.
    if !version::version_supported(login.version, state.app_version) {
        return Err(bad(VERSION_MESSAGE));
    }

    let login_id = normalize::normalize(&login.username);
    let user = repo::find_user_by_login(&state.pool, &login_id)
        .await
        .map_err(internal)?;

    // Unknown accounts are checked against the placeholder hash.
    let stored_hash = user.as_ref().map(|u| u.password_hash.clone());
    let password = login.password;
    let verified = hash_blocking(&state.hash_slots, state.hash_wait, move || {
        password::verify_for_account(&password, stored_hash.as_deref())
    })
    .await?;

    let user = match (user, verified) {
        (Some(user), true) => user,
        (None, _) | (Some(_), false) => return Err(bad(GENERIC_FAILURE)),
    };

    let session_key = session_key::generate_session_key();

    // Session + last_logged_in + outbox event, atomically.
    let event = events::Event::login(&user.username, &user.email);
    let payload = serde_json::to_value(&event).map_err(internal)?;
    repo::record_login(
        &state.pool,
        user.id,
        &session_key,
        state.session_ttl_minutes,
        repo::NewOutbox {
            event_id: &event.event_id,
            topic: events::USER_EVENTS_TOPIC,
            payload: &payload,
        },
    )
    .await
    .map_err(internal)?;

    Ok(warp::reply::json(&LoginResponse {
        session_key,
        username: user.username,
    }))
}

/// Resolve a username and session key to the account. Any mismatch (unknown
/// user, no session, expired session, wrong key) yields `None`.
async fn authenticate_session(
    state: &AppState,
    username: &str,
    session_key: &str,
) -> Result<Option<UserRow>, Rejection> {
    let user = repo::find_user_by_username(&state.pool, username)
        .await
        .map_err(internal)?;

    let session = match &user {
        Some(user) => repo::find_valid_session(&state.pool, user.id, Local::now().naive_local())
            .await
            .map_err(internal)?,
        None => None,
    };

    let matches = session.is_some_and(|s| secrets_equal(&s.session_key, session_key));
    Ok(user.filter(|_| matches))
}

async fn handle_user_data_retrieval(
    request_data: UserDataRequest,
    state: AppState,
) -> Result<impl Reply, Rejection> {
    let username = normalize::normalize(&request_data.username);
    let user = authenticate_session(&state, &username, &request_data.session_key)
        .await?
        .ok_or_else(|| bad(GENERIC_FAILURE))?;

    Ok(warp::reply::json(&UserData {
        username: user.username,
        email: Some(user.email),
        avatar: user.avatar,
    }))
}

async fn handle_user_data_update(
    request_data: UserDataUpdate,
    state: AppState,
) -> Result<impl Reply, Rejection> {
    let username = normalize::normalize(&request_data.username);
    let user = authenticate_session(&state, &username, &request_data.session_key)
        .await?
        .ok_or_else(|| bad(GENERIC_FAILURE))?;

    let new_username = request_data
        .new_username
        .map(|u| normalize::normalize(&u))
        .unwrap_or_else(|| user.username.clone());
    let email = request_data
        .email
        .map(|e| normalize::normalize(&e))
        .unwrap_or_else(|| user.email.clone());
    let avatar = request_data.avatar.or_else(|| user.avatar.clone());

    // Conflicts return the generic failure response.
    repo::update_profile(
        &state.pool,
        user.id,
        &new_username,
        &email,
        avatar.as_deref(),
    )
    .await
    .map_err(|_| bad(GENERIC_FAILURE))?;

    Ok(warp::reply::json(&UserData {
        username: new_username,
        email: Some(email),
        avatar,
    }))
}

async fn request_password_reset(
    req: RequestPassword,
    state: AppState,
) -> Result<impl Reply, Rejection> {
    let email = normalize::normalize(&req.email);

    let user = repo::find_user_by_email(&state.pool, &email)
        .await
        .map_err(internal)?;

    // Generate the OTP for every request.
    let otp_string = otp::generate_otp();
    let expires = otp::expires_at(Local::now().naive_local(), state.otp_ttl_minutes);

    if let Some(user) = user {
        // OTP row + outbox event, atomically.
        let event = events::Event::password_reset(&user.username, &user.email, &otp_string);
        let payload = serde_json::to_value(&event).map_err(internal)?;
        if let Err(err) = repo::create_password_reset(
            &state.pool,
            user.id,
            &otp_string,
            expires,
            repo::NewOutbox {
                event_id: &event.event_id,
                topic: events::USER_EVENTS_TOPIC,
                payload: &payload,
            },
        )
        .await
        {
            // Log write failures without changing the response.
            tracing::error!(error = %err, "failed to store password reset");
        }
    }

    Ok(warp::reply::json(&"OTP Sent to email address".to_string()))
}

async fn check_otp(req: OTPSubmit, state: AppState) -> Result<impl Reply, Rejection> {
    let email = normalize::normalize(&req.email);

    // Hash the new password before checking the OTP.
    let new_password = req.password;
    let password_hash = hash_blocking(&state.hash_slots, state.hash_wait, move || {
        password::hash_password(&new_password)
    })
    .await?
    .map_err(internal)?;

    let user = repo::find_user_by_email(&state.pool, &email)
        .await
        .map_err(internal)?;

    let now = Local::now().naive_local();
    let otp = match &user {
        Some(user) => repo::find_active_otp(&state.pool, user.id, now)
            .await
            .map_err(internal)?,
        None => None,
    };
    let code_matches = otp.is_some_and(|row| secrets_equal(&row.code, &req.otp));

    let user = match (user, code_matches) {
        (Some(user), true) => user,
        (None, _) | (Some(_), false) => return Err(bad(GENERIC_FAILURE)),
    };

    repo::update_password(&state.pool, user.id, &password_hash)
        .await
        .map_err(internal)?;
    repo::delete_otp(&state.pool, user.id)
        .await
        .map_err(internal)?;
    Ok(warp::reply::json(&"OTP match and valid".to_string()))
}

/// Build the warp router. Handlers are constructible in tests by passing a
/// test pool/state (with no Kafka producer).
pub fn build_router(
    state: AppState,
) -> impl Filter<Extract = impl Reply, Error = Infallible> + Clone {
    let get_health = warp::get()
        .and(warp::path("health"))
        .and_then(handle_get_health);

    let register_user = warp::post()
        .and(warp::path("register"))
        .and(warp::body::json())
        .and(with_state(state.clone()))
        .and_then(|req: RegisterUser, state: AppState| {
            let floor = state.response_floor;
            with_floor(floor, handle_register(req, state))
        });

    let login = warp::post()
        .and(warp::path("login"))
        .and(warp::body::json())
        .and(with_state(state.clone()))
        .and_then(|req: LoginRequest, state: AppState| {
            let floor = state.response_floor;
            with_floor(floor, handle_login(req, state))
        });

    let retrieve_user_data = warp::post()
        .and(warp::path("user_data"))
        .and(warp::body::json())
        .and(with_state(state.clone()))
        .and_then(|req: UserDataRequest, state: AppState| {
            let floor = state.response_floor;
            with_floor(floor, handle_user_data_retrieval(req, state))
        });

    let reset_request = warp::post()
        .and(warp::path("reset_request"))
        .and(warp::body::json())
        .and(with_state(state.clone()))
        .and_then(|req: RequestPassword, state: AppState| {
            let floor = state.response_floor;
            with_floor(floor, request_password_reset(req, state))
        });

    let otp_check = warp::post()
        .and(warp::path("check_otp"))
        .and(warp::body::json())
        .and(with_state(state.clone()))
        .and_then(|req: OTPSubmit, state: AppState| {
            let floor = state.response_floor;
            with_floor(floor, check_otp(req, state))
        });

    let update_user_data = warp::post()
        .and(warp::path("update_user_data"))
        .and(warp::body::json())
        .and(with_state(state))
        .and_then(|req: UserDataUpdate, state: AppState| {
            let floor = state.response_floor;
            with_floor(floor, handle_user_data_update(req, state))
        });

    register_user
        .or(login)
        .or(retrieve_user_data)
        .or(update_user_data)
        .or(reset_request)
        .or(otp_check)
        .or(get_health)
        .recover(handle_custom_rejection)
}
