//! Password reset by one-time code.

#[macro_use]
mod common;

use common::{as_json, test_state, APP_VERSION};
use serde_json::json;
use sqlx::MySqlPool;
use user_service::routes::build_router;
use user_service::routes::GENERIC_FAILURE;

#[sqlx::test(migrator = "user_service::db::MIGRATOR")]
async fn reset_otp_is_single_use(pool: MySqlPool) {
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
async fn reset_request_for_unknown_email_returns_success(pool: MySqlPool) {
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

#[sqlx::test(migrator = "user_service::db::MIGRATOR")]
async fn reset_request_response_ignores_account_existence(pool: MySqlPool) {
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
async fn check_otp_failures_return_identical_responses(pool: MySqlPool) {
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
