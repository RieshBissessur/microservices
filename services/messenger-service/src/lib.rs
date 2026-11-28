//! Messenger service: routes user events to email providers and records each
//! delivery attempt.

/// Environment configuration.
pub mod config;
/// Kafka consumer for user events.
pub mod consumer;
/// Database pool, row types and queries.
pub mod db;
/// Request and response bodies.
pub mod models;
/// Provider traits and the send error type.
pub mod provider;
/// Concrete providers.
pub mod providers;
/// Template rendering.
pub mod render;
/// HTTP routes.
pub mod routes;
/// Routing, sending and recording.
pub mod service;

pub use provider::{MessageSender, SendError};

use config::{Config, ConfigError};
use routes::build_router;
use service::{AppState, Registry};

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
}

/// Load configuration, connect to MySQL, run migrations, and serve HTTP until
/// the listener stops.
///
/// # Errors
///
/// Returns [`StartupError`] if configuration, the database or migrations fail.
pub async fn run() -> Result<(), StartupError> {
    dotenvy::dotenv().ok();
    init_tracing();

    let config = Config::from_env()?;

    let pool = db_core::connect(&config.database_url).await?;
    db_core::run_migrations(&pool, &db::MIGRATOR).await?;

    let state = AppState {
        pool,
        registry: Registry::live(
            config.sendgrid_base_url.clone(),
            config.smtp_from.clone(),
            config.smtp_host.clone(),
            config.smtp_port,
        ),
    };

    consumer::start_consumer(state.clone(), &config.kafka_brokers);

    let routes = build_router(state);
    tracing::info!(port = config.service_port, "messenger-service listening");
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
