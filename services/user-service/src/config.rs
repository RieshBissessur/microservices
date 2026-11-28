use std::env;
use std::str::FromStr;

/// Errors from reading the environment.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum ConfigError {
    /// A required environment variable is not set.
    #[error("missing required env var {0}")]
    Missing(&'static str),
    /// An environment variable is set but cannot be parsed.
    #[error("invalid value for {key}: {value:?}")]
    Invalid {
        /// Name of the variable.
        key: &'static str,
        /// The rejected value.
        value: String,
    },
}

/// Runtime configuration, read once at startup from the environment.
#[derive(Debug, Clone)]
pub struct Config {
    /// MySQL connection URL for `user_service`.
    pub database_url: String,
    /// HTTP port for the auth routes.
    pub service_port: u16,
    /// Lifetime of a password-reset OTP, in minutes.
    pub otp_ttl_minutes: i64,
    /// Lifetime of a login session, in minutes.
    pub session_ttl_minutes: i64,
    /// How often expired sessions are swept, in seconds.
    pub session_cleanup_interval_seconds: u64,
    /// How often the outbox is polled, in milliseconds.
    pub outbox_poll_ms: u64,
    /// Kafka bootstrap servers.
    pub kafka_brokers: String,
    /// Minimum duration of each auth response; must exceed the slowest real auth path.
    pub auth_response_floor_ms: u64,
}

impl Config {
    /// Read the configuration from the environment.
    ///
    /// # Errors
    ///
    /// Returns [`ConfigError::Missing`] if `DATABASE_URL` is unset, and
    /// [`ConfigError::Invalid`] if a numeric variable is set but does not parse.
    pub fn from_env() -> Result<Self, ConfigError> {
        Ok(Self {
            database_url: required("DATABASE_URL")?,
            service_port: parsed_or("SERVICE_PORT", 3030)?,
            otp_ttl_minutes: parsed_or("OTP_TTL_MINUTES", 120)?,
            session_ttl_minutes: parsed_or("SESSION_TTL_MINUTES", 10080)?,
            session_cleanup_interval_seconds: parsed_or("SESSION_CLEANUP_INTERVAL_SECONDS", 3600)?,
            outbox_poll_ms: parsed_or("OUTBOX_POLL_MS", 1000)?,
            kafka_brokers: env::var("KAFKA_BROKERS").unwrap_or_else(|_| "kafka:9092".to_string()),
            auth_response_floor_ms: parsed_or("AUTH_RESPONSE_FLOOR_MS", 500)?,
        })
    }
}

fn required(key: &'static str) -> Result<String, ConfigError> {
    env::var(key).map_err(|_| ConfigError::Missing(key))
}

fn parsed_or<T: FromStr>(key: &'static str, default: T) -> Result<T, ConfigError> {
    Ok(optional_parsed(key)?.unwrap_or(default))
}

fn optional_parsed<T: FromStr>(key: &'static str) -> Result<Option<T>, ConfigError> {
    match env::var(key) {
        Err(_) => Ok(None),
        Ok(value) => value
            .parse()
            .map(Some)
            .map_err(|_| ConfigError::Invalid { key, value }),
    }
}

#[cfg(test)]
mod tests;
