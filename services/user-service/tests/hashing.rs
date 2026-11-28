//! Bounded hashing capacity.

#[macro_use]
mod common;

use common::{test_state, APP_VERSION};
use serde_json::json;
use sqlx::MySqlPool;
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::Semaphore;
use user_service::routes::build_router;

/// Requests are refused with 503 when no hashing slot frees within the wait.
#[sqlx::test(migrator = "user_service::db::MIGRATOR")]
async fn exhausted_hashing_capacity_returns_503(pool: MySqlPool) {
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
