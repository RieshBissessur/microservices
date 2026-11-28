//! Login behaviour: credentials, versions, bookkeeping.

#[macro_use]
mod common;

use chrono::NaiveDateTime;
use common::{as_json, test_state, APP_VERSION};
use serde_json::json;
use sqlx::MySqlPool;
use user_service::routes::build_router;
use user_service::routes::GENERIC_FAILURE;

#[sqlx::test(migrator = "user_service::db::MIGRATOR")]
async fn login_accepts_email_as_username(pool: MySqlPool) {
    let api = build_router(test_state(pool.clone()));
    register!(&api, "bob", "bob@example.com", "pw");

    let (status, _) = post!(
        &api,
        "/login",
        json!({ "username": "bob@example.com", "password": "pw", "version": APP_VERSION })
    );
    assert_eq!(status, 200);
}

#[sqlx::test(migrator = "user_service::db::MIGRATOR")]
async fn login_with_wrong_password_is_rejected(pool: MySqlPool) {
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
async fn login_with_old_version_is_rejected(pool: MySqlPool) {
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
async fn second_login_advances_last_logged_in(pool: MySqlPool) {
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
async fn login_enqueues_outbox_event(pool: MySqlPool) {
    register_and_login!(&pool, "mara", "mara@example.com", "pw");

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

/// Every failed login returns the same response, whether the account is unknown,
/// the password is wrong, the login is a username or an email, or the stored hash is malformed.
#[sqlx::test(migrator = "user_service::db::MIGRATOR")]
async fn login_failures_return_identical_responses(pool: MySqlPool) {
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
async fn version_gate_runs_before_account_lookup(pool: MySqlPool) {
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

/// A duplicate registration returns the same response as a new one and leaves the existing account unchanged.
#[sqlx::test(migrator = "user_service::db::MIGRATOR")]
async fn register_duplicate_matches_success_response(pool: MySqlPool) {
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
