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

/// Runtime configuration for the messenger service.
#[derive(Debug, Clone)]
pub struct Config {
    /// MySQL connection URL for `messenger_service`.
    pub database_url: String,
    /// HTTP port for `POST /send`.
    pub service_port: u16,
    /// Kafka bootstrap servers.
    pub kafka_brokers: String,
    /// SendGrid API base URL.
    pub sendgrid_base_url: String,
    /// Fallback sender address for SMTP.
    pub smtp_from: String,
    /// SMTP host override; unset means the provider config decides.
    pub smtp_host: Option<String>,
    /// SMTP port override; unset means the provider config decides.
    pub smtp_port: Option<u16>,
}

impl Config {
    /// Read the configuration from the environment.
    ///
    /// # Errors
    ///
    /// Returns [`ConfigError::Missing`] if `MESSENGER_DATABASE_URL` is unset, and
    /// [`ConfigError::Invalid`] if a numeric variable is set but does not parse.
    pub fn from_env() -> Result<Self, ConfigError> {
        Ok(Self {
            database_url: required("MESSENGER_DATABASE_URL")?,
            service_port: parsed_or("MESSENGER_PORT", 3031)?,
            kafka_brokers: env::var("KAFKA_BROKERS").unwrap_or_else(|_| "kafka:9092".to_string()),
            sendgrid_base_url: env::var("SENDGRID_BASE_URL")
                .unwrap_or_else(|_| "https://api.sendgrid.com".to_string()),
            smtp_from: env::var("SMTP_FROM")
                .unwrap_or_else(|_| "no-reply@pattern-shop.local".to_string()),
            smtp_host: env::var("SMTP_HOST").ok(),
            smtp_port: optional_parsed("SMTP_PORT")?,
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
