//! Response timing: minimum duration and latency parity.

#[macro_use]
mod common;

use common::{test_state, APP_VERSION};
use serde_json::json;
use sqlx::MySqlPool;
use std::time::{Duration, Instant};
use user_service::routes::build_router;

#[sqlx::test(migrator = "user_service::db::MIGRATOR")]
async fn responses_respect_minimum_duration(pool: MySqlPool) {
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

/// Measures median login latency for a known and an unknown account. Slow, so run explicitly:
///   cargo test -p user-service --test timing -- --ignored login_latency
#[sqlx::test(migrator = "user_service::db::MIGRATOR")]
#[ignore = "timing measurement; slow, run explicitly"]
async fn login_latency_matches_for_known_and_unknown_accounts(pool: MySqlPool) {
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
    samples
        .get(samples.len() / 2)
        .copied()
        .unwrap_or(Duration::ZERO)
}
