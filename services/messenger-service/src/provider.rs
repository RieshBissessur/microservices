use std::collections::HashMap;

use async_trait::async_trait;

use crate::render::RenderError;

/// Errors from building or delivering a message.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum SendError {
    /// The provider has no credentials configured.
    #[error("{provider} api key not configured")]
    NotConfigured {
        /// Provider that has no credentials.
        provider: &'static str,
    },
    /// A provider setting is missing or has an invalid value.
    #[error("invalid {key} in provider config: {value:?}")]
    InvalidConfig {
        /// Name of the setting.
        key: &'static str,
        /// The rejected value.
        value: String,
    },
    /// An address is not a valid mailbox.
    #[error("invalid {field} address: {source}")]
    InvalidAddress {
        /// Which address was rejected: `from` or `to`.
        field: &'static str,
        /// Why the address is invalid.
        #[source]
        source: lettre::address::AddressError,
    },
    /// The email could not be assembled.
    #[error("failed to build email: {0}")]
    Message(#[from] lettre::error::Error),
    /// The SMTP transport failed.
    #[error("smtp transport error: {0}")]
    Smtp(#[from] lettre::transport::smtp::Error),
    /// The in-memory transport failed.
    #[error("stub transport error: {0}")]
    Stub(#[from] lettre::transport::stub::Error),
    /// The blocking task that performs delivery did not finish.
    #[error("delivery task failed: {0}")]
    Join(#[from] tokio::task::JoinError),
    /// The HTTP request to the provider failed.
    #[error("http request failed: {0}")]
    Http(#[from] reqwest::Error),
    /// The provider answered with a non-success status.
    #[error("{provider} returned {status}")]
    ProviderStatus {
        /// Provider that answered.
        provider: &'static str,
        /// The HTTP status it returned.
        status: reqwest::StatusCode,
    },
    /// Template rendering failed.
    #[error(transparent)]
    Render(#[from] RenderError),
    /// A JSON value in the provider config could not be decoded.
    #[error("invalid provider config JSON: {0}")]
    ConfigJson(#[from] serde_json::Error),
}

/// Delivers one rendered message.
#[async_trait]
pub trait MessageSender: Send + Sync {
    /// Render and deliver one message to `to`.
    ///
    /// # Errors
    ///
    /// Returns [`SendError`] if rendering, building or delivery fails.
    async fn send(&self, to: &str, variables: &HashMap<String, String>) -> Result<(), SendError>;
}

/// SMTP transport seam (live `SmtpTransport` or `StubTransport` in tests).
pub trait EmailTransport: Send + Sync {
    /// Hand a built email to the transport.
    ///
    /// # Errors
    ///
    /// Returns [`SendError`] if the transport rejects or fails to send the email.
    fn send_email(&self, email: &lettre::Message) -> Result<(), SendError>;
}

impl EmailTransport for lettre::SmtpTransport {
    fn send_email(&self, email: &lettre::Message) -> Result<(), SendError> {
        use lettre::Transport;
        self.send(email)?;
        Ok(())
    }
}

impl EmailTransport for lettre::transport::stub::StubTransport {
    fn send_email(&self, email: &lettre::Message) -> Result<(), SendError> {
        use lettre::Transport;
        self.send(email)?;
        Ok(())
    }
}
