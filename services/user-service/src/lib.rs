//! User service: accounts, login sessions and password reset over HTTP.

/// Shared request-comparison helpers.
pub mod compare;
/// Environment configuration.
pub mod config;
/// Database pool, row types and queries.
pub mod db;
/// Request, response and rejection types.
pub mod models;
/// Username and email normalization.
pub mod normalize;
/// One-time codes for password reset.
pub mod otp;
/// Argon2 password hashing and verification.
pub mod password;
/// Kafka publisher for outbox events.
pub mod producer;
/// HTTP routes and handlers.
pub mod routes;
/// Session key generation.
pub mod session_key;
/// Response timing and hashing capacity.
pub mod timing;
/// Client version check.
pub mod version;
/// Background tasks: session cleanup and outbox publishing.
pub mod workers;

use std::sync::Arc;
use std::time::Duration;

use config::{Config, ConfigError};
use routes::{build_router, AppState};
use tokio::sync::Semaphore;

/// Application version used by the login version gate (preserved from legacy).
pub const APP_VERSION: f32 = 0.1;

/// How long a request waits for a hashing slot before it is refused with a 503.
const AUTH_HASH_WAIT: Duration = Duration::from_secs(2);

/// Errors that stop the service from starting.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum StartupError {
    /// The environment is missing or has an invalid value.
    #[error(transparent)]
    Config(#[from] ConfigError),
    /// The database could not be reached.
    #[error("database connection failed: {0}")]
    Database(#[from] sqlx::Error),
    /// Embedded migrations could not be applied.
    #[error("database migrations failed: {0}")]
    Migrate(#[from] sqlx::migrate::MigrateError),
    /// The Kafka producer could not be created.
    #[error("kafka producer failed to start: {0}")]
    Kafka(#[from] rdkafka::error::KafkaError),
}

/// One concurrent hash per CPU core.
fn hash_concurrency() -> usize {
    std::thread::available_parallelism()
        .map(|n| n.get())
        .unwrap_or(4)
}

/// Load configuration, connect to MySQL, run migrations, start the background
/// workers, and serve HTTP until the listener stops.
///
/// # Errors
///
/// Returns [`StartupError`] if configuration, the database, migrations or the
/// Kafka producer fail to initialize.
pub async fn run() -> Result<(), StartupError> {
    dotenvy::dotenv().ok();
    init_tracing();

    let config = Config::from_env()?;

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
    // Fails only when a global subscriber is already installed (for example in
    // tests), in which case the existing subscriber is kept.
    let _ = tracing_subscriber::fmt().with_env_filter(filter).try_init();
}
