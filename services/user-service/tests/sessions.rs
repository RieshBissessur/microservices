//! Session keys and profile reads and updates.

#[macro_use]
mod common;

use common::{as_json, test_state, APP_VERSION};
use serde_json::json;
use sqlx::MySqlPool;
use user_service::routes::build_router;

#[sqlx::test(migrator = "user_service::db::MIGRATOR")]
async fn session_authorizes_user_data_read(pool: MySqlPool) {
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
async fn user_data_with_wrong_session_key_is_rejected(pool: MySqlPool) {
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
async fn user_data_without_login_is_rejected(pool: MySqlPool) {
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
async fn user_data_failures_return_identical_responses(pool: MySqlPool) {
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
async fn update_conflict_matches_bad_session_response(pool: MySqlPool) {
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
