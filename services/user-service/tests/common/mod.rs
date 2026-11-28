//! Helpers shared by the integration test crates. Not every crate uses every
//! helper, so unused ones are allowed here.

#![allow(dead_code, unused_macros, unused_imports)]

use serde_json::Value;
use sqlx::MySqlPool;
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::Semaphore;
use user_service::routes::AppState;

pub const APP_VERSION: f32 = 0.1;

/// A test state with no Kafka producer (publishing is skipped) so no external
/// services are needed. The response floor is zero unless a test sets it.
pub fn test_state(pool: MySqlPool) -> AppState {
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

pub fn as_json(raw: &str) -> Value {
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
pub struct Shape {
    pub status: u16,
    pub content_type: String,
    pub body: String,
}

macro_rules! shape {
    ($api:expr, $path:expr, $body:expr) => {{
        let res = warp::test::request()
            .method("POST")
            .path($path)
            .json(&$body)
            .reply($api)
            .await;
        $crate::common::Shape {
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
            serde_json::json!({ "username": $username, "email": $email, "password": $password })
        )
        .0
    };
}

macro_rules! register_and_login {
    ($pool:expr, $username:expr, $email:expr, $password:expr) => {{
        let api = user_service::routes::build_router($crate::common::test_state($pool.clone()));
        assert_eq!(register!(&api, $username, $email, $password), 200);
        let (status, raw) = post!(
            &api,
            "/login",
            serde_json::json!({ "username": $username, "password": $password, "version": $crate::common::APP_VERSION })
        );
        assert_eq!(status, 200, "login should succeed");
        (api, $crate::common::as_json(&raw)["session_key"].as_str().unwrap().to_string())
    }};
}
