//! HTTP integration tests: `warp::test` + real MySQL (`#[sqlx::test]`).
//!
//!   DATABASE_URL="mysql://root:<MYSQL_ROOT_PASSWORD>@127.0.0.1:3306/user_service" \
//!     cargo test -p user-service --tests
//! (or `make test-integration` — it reads the password from .env)

use chrono::NaiveDateTime;
use serde_json::{json, Value};
use sqlx::MySqlPool;
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::sync::Semaphore;
use user_service::routes::{build_router, AppState, GENERIC_FAILURE};

const APP_VERSION: f32 = 0.1;

/// A test state with no Kafka producer (publishing is skipped) so no external
/// services are needed. The response floor is zero unless a test sets it.
fn test_state(pool: MySqlPool) -> AppState {
    AppState {
        pool,
        otp_ttl_minutes: 120,
        session_ttl_minutes: 10080,
        app_version: APP_VERSION,
        producer: None,
        response_floor: Duration::ZERO,
        hash_slots: Arc::new(Semaphore::new(8)),
        hash_wait: Duration::from_secs(2),
    }
}

fn as_json(raw: &str) -> Value {
    serde_json::from_str(raw).unwrap_or(Value::Null)
}

/// POST `body` to `path` and return `(status, raw_body)`.
/// Error responses are HTML, success responses are JSON, so callers parse when
/// they expect JSON.
macro_rules! post {
    ($api:expr, $path:expr, $body:expr) => {{
        let res = warp::test::request()
            .method("POST")
            .path($path)
            .json(&$body)
            .reply($api)
            .await;
        (
            res.status().as_u16(),
            String::from_utf8_lossy(res.body()).to_string(),
        )
    }};
}

/// Everything a client receives in a response.
#[derive(Debug, PartialEq, Eq)]
struct Shape {
    status: u16,
    content_type: String,
    body: String,
}

macro_rules! shape {
    ($api:expr, $path:expr, $body:expr) => {{
        let res = warp::test::request()
            .method("POST")
            .path($path)
            .json(&$body)
            .reply($api)
            .await;
        Shape {
            status: res.status().as_u16(),
            content_type: res
                .headers()
                .get("content-type")
                .and_then(|v| v.to_str().ok())
                .unwrap_or_default()
                .to_string(),
            body: String::from_utf8_lossy(res.body()).to_string(),
        }
    }};
}

macro_rules! register {
    ($api:expr, $username:expr, $email:expr, $password:expr) => {
        post!(
            $api,
            "/register",
            json!({ "username": $username, "email": $email, "password": $password })
        )
        .0
    };
}

macro_rules! register_and_login {
    ($pool:expr, $username:expr, $email:expr, $password:expr) => {{
        let api = build_router(test_state($pool.clone()));
        assert_eq!(register!(&api, $username, $email, $password), 200);
        let (status, raw) = post!(
            &api,
            "/login",
            json!({ "username": $username, "password": $password, "version": APP_VERSION })
        );
        assert_eq!(status, 200, "login should succeed");
        (api, as_json(&raw)["session_key"].as_str().unwrap().to_string())
    }};
}

#[sqlx::test(migrator = "user_service::db::MIGRATOR")]
async fn register_login_user_data_happy_path(pool: MySqlPool) {
    let api = build_router(test_state(pool.clone()));

    let (status, raw) = post!(
        &api,
        "/register",
        json!({ "username": "Alice", "email": "Alice@Example.com", "password": "secret123" })
    );
    assert_eq!(status, 200);
    let body = as_json(&raw);
    assert_eq!(body["session_key"], "");
    assert_eq!(body["username"], "alice"); // normalized on write

    let (status, raw) = post!(
        &api,
        "/login",
        json!({ "username": "alice", "password": "secret123", "version": APP_VERSION })
    );
    assert_eq!(status, 200);
    let session_key = as_json(&raw)["session_key"].as_str().unwrap().to_string();
    assert_eq!(session_key.len(), 32);

    let (status, raw) = post!(
        &api,
        "/user_data",
        json!({ "username": "alice", "session_key": session_key })
    );
    assert_eq!(status, 200);
    let body = as_json(&raw);
    assert_eq!(body["username"], "alice");
    assert_eq!(body["email"], "alice@example.com");
}

#[sqlx::test(migrator = "user_service::db::MIGRATOR")]
async fn login_with_email_works(pool: MySqlPool) {
    let api = build_router(test_state(pool.clone()));
    register!(&api, "bob", "bob@example.com", "pw");

    let (status, _) = post!(
        &api,
        "/login",
        json!({ "username": "bob@example.com", "password": "pw", "version": APP_VERSION })
    );
    assert_eq!(status, 200);
}

/// A duplicate registration returns the same response as a new one and leaves the existing account unchanged.
#[sqlx::test(migrator = "user_service::db::MIGRATOR")]
async fn register_collisions_look_like_success_and_keep_the_original(pool: MySqlPool) {
    let api = build_router(test_state(pool.clone()));
    let created = shape!(
        &api,
        "/register",
        json!({ "username": "rory", "email": "rory@example.com", "password": "original" })
    );
    assert_eq!(created.status, 200);

    let dup_username = shape!(
        &api,
        "/register",
        json!({ "username": "Rory", "email": "other@example.com", "password": "hijack" })
    );
    assert_eq!(dup_username, created);

    let dup_email = shape!(
        &api,
        "/register",
        json!({ "username": "other", "email": "RORY@example.com", "password": "hijack" })
    );
    assert_eq!(dup_email.status, created.status);
    assert_eq!(dup_email.content_type, created.content_type);
    assert_eq!(
        as_json(&dup_email.body),
        json!({ "session_key": "", "username": "other" })
    );

    // The original password works; the duplicate's password does not.
    let (status, _) = post!(
        &api,
        "/login",
        json!({ "username": "rory", "password": "original", "version": APP_VERSION })
    );
    assert_eq!(status, 200);
    let (status, _) = post!(
        &api,
        "/login",
        json!({ "username": "rory", "password": "hijack", "version": APP_VERSION })
    );
    assert_eq!(status, 400);

    // The "other" account was never created.
    let (status, _) = post!(
        &api,
        "/login",
        json!({ "username": "other", "password": "hijack", "version": APP_VERSION })
    );
    assert_eq!(status, 400);
}

#[sqlx::test(migrator = "user_service::db::MIGRATOR")]
async fn wrong_password_rejected(pool: MySqlPool) {
    let api = build_router(test_state(pool.clone()));
    register!(&api, "erin", "erin@example.com", "correct");

    let (status, _) = post!(
        &api,
        "/login",
        json!({ "username": "erin", "password": "wrong", "version": APP_VERSION })
    );
    assert_eq!(status, 400);
}

#[sqlx::test(migrator = "user_service::db::MIGRATOR")]
async fn bad_session_key_rejected(pool: MySqlPool) {
    let api = build_router(test_state(pool.clone()));
    register!(&api, "frank", "frank@example.com", "pw");

    let (status, _) = post!(
        &api,
        "/user_data",
        json!({ "username": "frank", "session_key": "not-the-key" })
    );
    assert_eq!(status, 400);
}

#[sqlx::test(migrator = "user_service::db::MIGRATOR")]
async fn missing_session_key_rejected(pool: MySqlPool) {
    let api = build_router(test_state(pool.clone()));
    register!(&api, "gina", "gina@example.com", "pw");

    // No login → no session row at all.
    let (status, _) = post!(
        &api,
        "/user_data",
        json!({ "username": "gina", "session_key": "anything" })
    );
    assert_eq!(status, 400);
}

#[sqlx::test(migrator = "user_service::db::MIGRATOR")]
async fn version_gate_rejects_old_client(pool: MySqlPool) {
    let api = build_router(test_state(pool.clone()));
    register!(&api, "henry", "henry@example.com", "pw");

    let (status, raw) = post!(
        &api,
        "/login",
        json!({ "username": "henry", "password": "pw", "version": 0.0 })
    );
    assert_eq!(status, 400);
    assert!(
        raw.contains("Please update application version"),
        "raw={raw}"
    );
}

#[sqlx::test(migrator = "user_service::db::MIGRATOR")]
async fn update_user_data_persists(pool: MySqlPool) {
    let (api, session) = register_and_login!(&pool, "ivy", "ivy@example.com", "pw");

    let (status, raw) = post!(
        &api,
        "/update_user_data",
        json!({
            "username": "ivy",
            "new_username": "ivy_new",
            "email": "ivy_new@example.com",
            "avatar": "https://example.com/a.png",
            "session_key": session
        })
    );
    assert_eq!(status, 200);
    let body = as_json(&raw);
    assert_eq!(body["username"], "ivy_new");
    assert_eq!(body["email"], "ivy_new@example.com");

    // Re-read through the API using the renamed login and the same session.
    let (status, raw) = post!(
        &api,
        "/user_data",
        json!({ "username": "ivy_new", "session_key": session })
    );
    assert_eq!(status, 200);
    let body = as_json(&raw);
    assert_eq!(body["username"], "ivy_new");
    assert_eq!(body["email"], "ivy_new@example.com");
    assert_eq!(body["avatar"], "https://example.com/a.png");
}

#[sqlx::test(migrator = "user_service::db::MIGRATOR")]
async fn reset_flow_is_single_use(pool: MySqlPool) {
    let api = build_router(test_state(pool.clone()));
    register!(&api, "jack", "jack@example.com", "oldpass");

    let (status, _) = post!(
        &api,
        "/reset_request",
        json!({ "email": "jack@example.com" })
    );
    assert_eq!(status, 200);

    let code: String = sqlx::query_scalar(
        "SELECT code FROM password_reset_otps WHERE user_id = (SELECT id FROM users WHERE email = ?)",
    )
    .bind("jack@example.com")
    .fetch_one(&pool)
    .await
    .expect("OTP row should exist after reset_request");
    assert_eq!(code.len(), 4);

    let (status, raw) = post!(
        &api,
        "/check_otp",
        json!({ "otp": code, "email": "jack@example.com", "password": "newpass" })
    );
    assert_eq!(status, 200);
    assert!(raw.contains("OTP match and valid"), "raw={raw}");

    // Row deleted → single-use.
    let remaining: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM password_reset_otps WHERE user_id = (SELECT id FROM users WHERE email = ?)",
    )
    .bind("jack@example.com")
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(remaining, 0);

    // New password works, old one does not.
    let (status, _) = post!(
        &api,
        "/login",
        json!({ "username": "jack", "password": "newpass", "version": APP_VERSION })
    );
    assert_eq!(status, 200);

    let (status, _) = post!(
        &api,
        "/login",
        json!({ "username": "jack", "password": "oldpass", "version": APP_VERSION })
    );
    assert_eq!(status, 400);

    // Reusing the consumed OTP fails.
    let (status, raw) = post!(
        &api,
        "/check_otp",
        json!({ "otp": code, "email": "jack@example.com", "password": "again" })
    );
    assert_eq!(status, 400);
    assert!(raw.contains(GENERIC_FAILURE), "raw={raw}");
}

#[sqlx::test(migrator = "user_service::db::MIGRATOR")]
async fn reset_request_unknown_email_looks_like_success(pool: MySqlPool) {
    let api = build_router(test_state(pool.clone()));
    let (status, raw) = post!(
        &api,
        "/reset_request",
        json!({ "email": "nobody@example.com" })
    );
    assert_eq!(status, 200);
    assert_eq!(as_json(&raw), json!("OTP Sent to email address"));
}

#[sqlx::test(migrator = "user_service::db::MIGRATOR")]
async fn last_logged_in_advances_on_second_login(pool: MySqlPool) {
    let api = build_router(test_state(pool.clone()));
    register!(&api, "kim", "kim@example.com", "pw");

    let login = json!({ "username": "kim", "password": "pw", "version": APP_VERSION });
    post!(&api, "/login", login.clone());
    let first: Option<NaiveDateTime> =
        sqlx::query_scalar("SELECT last_logged_in FROM users WHERE username = 'kim'")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert!(first.is_some(), "last_logged_in should be set on login");

    // MySQL DATETIME has second precision; wait for the clock to tick.
    tokio::time::sleep(std::time::Duration::from_millis(1100)).await;
    post!(&api, "/login", login);
    let second: Option<NaiveDateTime> =
        sqlx::query_scalar("SELECT last_logged_in FROM users WHERE username = 'kim'")
            .fetch_one(&pool)
            .await
            .unwrap();

    assert!(second > first, "second login should advance last_logged_in");
}

#[sqlx::test(migrator = "user_service::db::MIGRATOR")]
async fn expired_session_is_rejected_and_swept(pool: MySqlPool) {
    let (api, session) = register_and_login!(&pool, "lena", "lena@example.com", "pw");

    // Force the session into the past.
    sqlx::query(
        "UPDATE sessions SET expires_at = DATE_SUB(CURRENT_TIMESTAMP, INTERVAL 1 MINUTE) WHERE session_key = ?",
    )
    .bind(&session)
    .execute(&pool)
    .await
    .unwrap();

    let (status, _) = post!(
        &api,
        "/user_data",
        json!({ "username": "lena", "session_key": session })
    );
    assert_eq!(status, 400, "expired session must be rejected");

    // Cleanup sweep removes it.
    let removed =
        user_service::db::delete_expired_sessions(&pool, chrono::Local::now().naive_local())
            .await
            .unwrap();
    assert_eq!(removed, 1);
}

#[sqlx::test(migrator = "user_service::db::MIGRATOR")]
async fn login_enqueues_outbox_event(pool: MySqlPool) {
    let _ = register_and_login!(&pool, "mara", "mara@example.com", "pw");

    let (topic, payload): (String, serde_json::Value) = sqlx::query_as(
        "SELECT topic, payload FROM outbox WHERE published_at IS NULL ORDER BY id DESC LIMIT 1",
    )
    .fetch_one(&pool)
    .await
    .expect("login should enqueue an outbox row");

    assert_eq!(topic, "user-events");
    assert_eq!(payload["event_type"], "user.login");
    assert_eq!(payload["username"], "mara");
}

#[sqlx::test(migrator = "user_service::db::MIGRATOR")]
async fn reset_request_enqueues_outbox_event(pool: MySqlPool) {
    let api = build_router(test_state(pool.clone()));
    register!(&api, "nina", "nina@example.com", "pw");

    let (status, _) = post!(
        &api,
        "/reset_request",
        json!({ "email": "nina@example.com" })
    );
    assert_eq!(status, 200);

    let (topic, payload): (String, serde_json::Value) = sqlx::query_as(
        "SELECT topic, payload FROM outbox WHERE published_at IS NULL ORDER BY id DESC LIMIT 1",
    )
    .fetch_one(&pool)
    .await
    .expect("reset_request should enqueue an outbox row");

    assert_eq!(topic, "user-events");
    assert_eq!(payload["event_type"], "user.password_reset_requested");
    assert!(payload["payload"]["otp"].as_str().unwrap().len() == 4);
}

/// The shared `db-core` helpers return *any* `FromRow` struct; exercise
/// `find_by_id` against a real MySQL row.
#[sqlx::test(migrator = "user_service::db::MIGRATOR")]
async fn db_core_find_by_id_returns_a_row(pool: MySqlPool) {
    let api = build_router(test_state(pool.clone()));
    register!(&api, "oscar", "oscar@example.com", "pw");

    let id: u64 = sqlx::query_scalar("SELECT id FROM users WHERE username = 'oscar'")
        .fetch_one(&pool)
        .await
        .expect("registered user should exist");

    let user: user_service::db::UserRow = db_core::find_by_id(
        &pool,
        "users",
        &[
            "id",
            "guid",
            "username",
            "email",
            "password_hash",
            "avatar",
            "last_logged_in",
        ],
        id,
    )
    .await
    .expect("query should succeed")
    .expect("user row should exist");

    assert_eq!(user.id, id);
    assert_eq!(user.username, "oscar");
}

/// Every failed login returns the same response, whether the account is unknown,
/// the password is wrong, the login is a username or an email, or the stored hash is malformed.
#[sqlx::test(migrator = "user_service::db::MIGRATOR")]
async fn login_failures_are_indistinguishable(pool: MySqlPool) {
    let api = build_router(test_state(pool.clone()));
    register!(&api, "quinn", "quinn@example.com", "right-pass");
    let login =
        |user: &str| json!({ "username": user, "password": "wrong", "version": APP_VERSION });

    let unknown = shape!(&api, "/login", login("nobody"));
    let wrong_password = shape!(&api, "/login", login("quinn"));
    let wrong_by_email = shape!(&api, "/login", login("quinn@example.com"));

    assert_eq!(unknown.status, 400);
    assert_eq!(unknown.body, format!("Bad Request: {GENERIC_FAILURE}"));
    assert_eq!(unknown, wrong_password);
    assert_eq!(unknown, wrong_by_email);

    // A malformed stored hash returns the same response.
    sqlx::query("UPDATE users SET password_hash = 'not-a-phc-string' WHERE username = 'quinn'")
        .execute(&pool)
        .await
        .unwrap();
    let corrupt = shape!(&api, "/login", login("quinn"));
    assert_eq!(unknown, corrupt);
}

#[sqlx::test(migrator = "user_service::db::MIGRATOR")]
async fn user_data_failures_are_indistinguishable(pool: MySqlPool) {
    let (api, session) = register_and_login!(&pool, "tom", "tom@example.com", "pw");
    register!(&api, "uma", "uma@example.com", "pw"); // no login, so no session

    let unknown_user = shape!(
        &api,
        "/user_data",
        json!({ "username": "ghost", "session_key": session })
    );
    let wrong_key = shape!(
        &api,
        "/user_data",
        json!({ "username": "tom", "session_key": "not-the-key" })
    );
    let no_session = shape!(
        &api,
        "/user_data",
        json!({ "username": "uma", "session_key": "anything" })
    );

    assert_eq!(unknown_user.status, 400);
    assert_eq!(unknown_user, wrong_key);
    assert_eq!(unknown_user, no_session);
}

#[sqlx::test(migrator = "user_service::db::MIGRATOR")]
async fn update_conflict_is_indistinguishable_from_a_bad_session(pool: MySqlPool) {
    let (api, session) = register_and_login!(&pool, "vic", "vic@example.com", "pw");
    register!(&api, "walt", "walt@example.com", "pw");

    let conflict = shape!(
        &api,
        "/update_user_data",
        json!({ "username": "vic", "new_username": "walt", "session_key": session })
    );
    let bad_session = shape!(
        &api,
        "/update_user_data",
        json!({ "username": "vic", "new_username": "x", "session_key": "nope" })
    );
    assert_eq!(conflict, bad_session);

    // The rejected update changed nothing.
    let (status, raw) = post!(
        &api,
        "/user_data",
        json!({ "username": "vic", "session_key": session })
    );
    assert_eq!(status, 200);
    assert_eq!(as_json(&raw)["username"], "vic");
}

#[sqlx::test(migrator = "user_service::db::MIGRATOR")]
async fn reset_request_is_indistinguishable_for_known_and_unknown_emails(pool: MySqlPool) {
    let api = build_router(test_state(pool.clone()));
    register!(&api, "sam", "sam@example.com", "pw");

    let known = shape!(
        &api,
        "/reset_request",
        json!({ "email": "sam@example.com" })
    );
    let unknown = shape!(
        &api,
        "/reset_request",
        json!({ "email": "ghost@example.com" })
    );

    assert_eq!(known.status, 200);
    assert_eq!(known, unknown);
}

/// Unknown email, wrong code and expired code return the same response. Only the correct code succeeds.
#[sqlx::test(migrator = "user_service::db::MIGRATOR")]
async fn check_otp_failures_are_indistinguishable(pool: MySqlPool) {
    let api = build_router(test_state(pool.clone()));
    register!(&api, "wren", "wren@example.com", "old");
    post!(
        &api,
        "/reset_request",
        json!({ "email": "wren@example.com" })
    );

    let code: String = sqlx::query_scalar(
        "SELECT code FROM password_reset_otps WHERE user_id = (SELECT id FROM users WHERE email = ?)",
    )
    .bind("wren@example.com")
    .fetch_one(&pool)
    .await
    .unwrap();
    let wrong = if code == "0000" { "0001" } else { "0000" };

    let unknown_email = shape!(
        &api,
        "/check_otp",
        json!({ "otp": code, "email": "ghost@example.com", "password": "new" })
    );
    let wrong_code = shape!(
        &api,
        "/check_otp",
        json!({ "otp": wrong, "email": "wren@example.com", "password": "new" })
    );
    assert_eq!(unknown_email.status, 400);
    assert_eq!(unknown_email, wrong_code);

    sqlx::query(
        "UPDATE password_reset_otps SET expires_at = DATE_SUB(CURRENT_TIMESTAMP, INTERVAL 1 MINUTE)",
    )
    .execute(&pool)
    .await
    .unwrap();
    let expired = shape!(
        &api,
        "/check_otp",
        json!({ "otp": code, "email": "wren@example.com", "password": "new" })
    );
    assert_eq!(unknown_email, expired);

    // The failed attempts did not change the password.
    let (status, _) = post!(
        &api,
        "/login",
        json!({ "username": "wren", "password": "old", "version": APP_VERSION })
    );
    assert_eq!(status, 200);
}

#[sqlx::test(migrator = "user_service::db::MIGRATOR")]
async fn version_gate_answers_before_any_account_lookup(pool: MySqlPool) {
    let api = build_router(test_state(pool.clone()));
    register!(&api, "yara", "yara@example.com", "pw");

    let unknown = shape!(
        &api,
        "/login",
        json!({ "username": "ghost", "password": "pw", "version": 0.0 })
    );
    let known = shape!(
        &api,
        "/login",
        json!({ "username": "yara", "password": "pw", "version": 0.0 })
    );
    assert_eq!(unknown, known);
    assert!(unknown.body.contains("Please update application version"));
}

#[sqlx::test(migrator = "user_service::db::MIGRATOR")]
async fn auth_responses_are_held_to_the_response_floor(pool: MySqlPool) {
    let mut state = test_state(pool.clone());
    state.response_floor = Duration::from_millis(300);
    let api = build_router(state);

    let start = Instant::now();
    post!(
        &api,
        "/reset_request",
        json!({ "email": "nobody@example.com" })
    );
    assert!(
        start.elapsed() >= Duration::from_millis(300),
        "reset_request returned in {:?}",
        start.elapsed()
    );

    let start = Instant::now();
    post!(
        &api,
        "/login",
        json!({ "username": "nobody", "password": "x", "version": APP_VERSION })
    );
    assert!(
        start.elapsed() >= Duration::from_millis(300),
        "login returned in {:?}",
        start.elapsed()
    );
}

/// Requests are refused with 503 when no hashing slot frees within the wait.
#[sqlx::test(migrator = "user_service::db::MIGRATOR")]
async fn hashing_backlog_returns_503(pool: MySqlPool) {
    let mut state = test_state(pool.clone());
    state.hash_slots = Arc::new(Semaphore::new(0));
    state.hash_wait = Duration::from_millis(50);
    let api = build_router(state);

    let (status, raw) = post!(
        &api,
        "/login",
        json!({ "username": "anyone", "password": "x", "version": APP_VERSION })
    );
    assert_eq!(status, 503);
    assert!(raw.contains("temporarily unavailable"), "raw={raw}");

    let (status, _) = post!(
        &api,
        "/register",
        json!({ "username": "late", "email": "late@example.com", "password": "x" })
    );
    assert_eq!(status, 503);
}

/// Measures median login latency for a known and an unknown account. Slow, so run explicitly:
///   cargo test -p user-service --test http -- --ignored login_timing
#[sqlx::test(migrator = "user_service::db::MIGRATOR")]
#[ignore = "timing measurement; slow, run explicitly"]
async fn login_timing_matches_for_known_and_unknown_accounts(pool: MySqlPool) {
    let api = build_router(test_state(pool.clone()));
    register!(&api, "timing", "timing@example.com", "right");

    const WARMUP: usize = 5;
    const SAMPLES: usize = 60;
    let mut known = Vec::with_capacity(SAMPLES);
    let mut unknown = Vec::with_capacity(SAMPLES);
    for i in 0..(WARMUP + SAMPLES) {
        let start = Instant::now();
        post!(
            &api,
            "/login",
            json!({ "username": "timing", "password": "wrong", "version": APP_VERSION })
        );
        let known_elapsed = start.elapsed();

        let start = Instant::now();
        post!(
            &api,
            "/login",
            json!({ "username": "ghost", "password": "wrong", "version": APP_VERSION })
        );
        let unknown_elapsed = start.elapsed();

        if i >= WARMUP {
            known.push(known_elapsed);
            unknown.push(unknown_elapsed);
        }
    }

    let known_median = median(known);
    let unknown_median = median(unknown);
    let ratio = known_median.as_secs_f64() / unknown_median.as_secs_f64();
    println!("known={known_median:?} unknown={unknown_median:?} ratio={ratio:.3}");
    assert!(
        (0.9..=1.1).contains(&ratio),
        "known={known_median:?} unknown={unknown_median:?} ratio={ratio:.3}"
    );
}

fn median(mut samples: Vec<Duration>) -> Duration {
    samples.sort();
    samples[samples.len() / 2]
}
