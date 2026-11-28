#![cfg_attr(
    not(test),
    deny(clippy::unwrap_used, clippy::expect_used, clippy::panic)
)]

pub mod compare;
pub mod config;
pub mod db;
pub mod models;
pub mod normalize;
pub mod otp;
pub mod password;
pub mod producer;
pub mod routes;
pub mod session_key;
pub mod timing;
pub mod version;
pub mod workers;

use std::sync::Arc;
use std::time::Duration;

use routes::{build_router, AppState};
use tokio::sync::Semaphore;

/// Application version used by the login version gate (preserved from legacy).
pub const APP_VERSION: f32 = 0.1;

/// How long a request waits for a hashing slot before it is refused with a 503.
const AUTH_HASH_WAIT: Duration = Duration::from_secs(2);

/// One concurrent hash per CPU core.
fn hash_concurrency() -> usize {
    std::thread::available_parallelism()
        .map(|n| n.get())
        .unwrap_or(4)
}

/// Bootstrap: load env, connect to MySQL, run migrations, serve HTTP.
pub async fn run() -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    dotenvy::dotenv().ok();
    init_tracing();

    let config = config::Config::from_env()?;

    let pool = db_core::connect(&config.database_url).await?;
    db_core::run_migrations(&pool, &db::MIGRATOR).await?;

    password::warm_up();

    let state = AppState {
        pool,
        otp_ttl_minutes: config.otp_ttl_minutes,
        session_ttl_minutes: config.session_ttl_minutes,
        app_version: APP_VERSION,
        producer: Some(producer::Producer::new(&config.kafka_brokers)?),
        response_floor: Duration::from_millis(config.auth_response_floor_ms),
        hash_slots: Arc::new(Semaphore::new(hash_concurrency())),
        hash_wait: AUTH_HASH_WAIT,
    };

    // Background workers: sweep expired sessions, publish the outbox to Kafka.
    workers::start_session_cleanup(state.pool.clone(), config.session_cleanup_interval_seconds);
    workers::start_outbox_publisher(state.clone(), config.outbox_poll_ms);

    let routes = build_router(state);
    tracing::info!(port = config.service_port, "user-service listening");
    warp::serve(routes)
        .run(([0, 0, 0, 0], config.service_port))
        .await;
    Ok(())
}

fn init_tracing() {
    use tracing_subscriber::EnvFilter;
    let filter = EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info"));
    let _ = tracing_subscriber::fmt().with_env_filter(filter).try_init();
}
