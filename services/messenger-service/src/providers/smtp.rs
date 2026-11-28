//! SMTP provider.

use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

use async_trait::async_trait;
use lettre::message::Mailbox;
use lettre::{Message, SmtpTransport};

use crate::db::{ProviderRow, SmtpFormatRow};
use crate::provider::{EmailTransport, MessageSender, SendError};
use crate::render::render;

/// Default SMTP port when neither an override nor the provider config sets one.
const DEFAULT_PORT: u16 = 1025;

/// Upper bound on one SMTP exchange, so a stalled relay cannot hold a send forever.
const SMTP_TIMEOUT: Duration = Duration::from_secs(10);

/// SMTP provider. The transport is injectable so tests can capture messages.
pub struct SmtpSender {
    /// Transport the message is handed to.
    pub transport: Arc<dyn EmailTransport>,
    /// Sender mailbox used for every message.
    pub from: Mailbox,
    /// Subject template, with `{{name}}` placeholders.
    pub subject_template: String,
    /// Body template, with `{{name}}` placeholders.
    pub body_template: String,
}

impl SmtpSender {
    /// Build a sender backed by a live, plaintext SMTP transport.
    ///
    /// Host and port precedence: override, then provider config, then the default.
    ///
    /// # Errors
    ///
    /// Returns [`SendError::InvalidConfig`] for a non-numeric or out-of-range
    /// port, and [`SendError::InvalidAddress`] if the sender address is invalid.
    pub fn from_provider(
        provider: &ProviderRow,
        format: &SmtpFormatRow,
        default_from: &str,
        host_override: Option<String>,
        port_override: Option<u16>,
    ) -> Result<Self, SendError> {
        let cfg = &provider.config;
        let host = host_override
            .or_else(|| cfg.get("host").and_then(|v| v.as_str()).map(String::from))
            .unwrap_or_else(|| "localhost".to_string());
        let port = match port_override {
            Some(port) => port,
            None => match cfg.get("port") {
                None => DEFAULT_PORT,
                Some(value) => value
                    .as_u64()
                    .and_then(|p| u16::try_from(p).ok())
                    .ok_or_else(|| SendError::InvalidConfig {
                        key: "port",
                        value: value.to_string(),
                    })?,
            },
        };
        let from_email = cfg
            .get("from_email")
            .and_then(|v| v.as_str())
            .unwrap_or(default_from);

        let from = parse_mailbox("from", from_email)?;
        tracing::info!(host = %host, port, "smtp transport ready");
        let transport = SmtpTransport::builder_dangerous(host)
            .port(port)
            .timeout(Some(SMTP_TIMEOUT))
            .build();
        Ok(Self {
            transport: Arc::new(transport),
            from,
            subject_template: format.subject_template.clone(),
            body_template: format.body_template.clone(),
        })
    }

    /// Build a sender with an injected transport, for tests.
    ///
    /// # Errors
    ///
    /// Returns [`SendError::InvalidAddress`] if `from_email` is not a valid mailbox.
    pub fn with_transport(
        transport: Arc<dyn EmailTransport>,
        from_email: &str,
        format: &SmtpFormatRow,
    ) -> Result<Self, SendError> {
        Ok(Self {
            transport,
            from: parse_mailbox("from", from_email)?,
            subject_template: format.subject_template.clone(),
            body_template: format.body_template.clone(),
        })
    }
}

fn parse_mailbox(field: &'static str, address: &str) -> Result<Mailbox, SendError> {
    address
        .parse()
        .map_err(|source| SendError::InvalidAddress { field, source })
}

#[async_trait]
impl MessageSender for SmtpSender {
    async fn send(&self, to: &str, variables: &HashMap<String, String>) -> Result<(), SendError> {
        let subject = render(&self.subject_template, variables)?;
        let body = render(&self.body_template, variables)?;
        let to_mailbox = parse_mailbox("to", to)?;

        let email = Message::builder()
            .from(self.from.clone())
            .to(to_mailbox)
            .subject(subject)
            .body(body)?;

        // Blocking SMTP I/O runs on the blocking pool so it cannot stall an async worker.
        let transport = Arc::clone(&self.transport);
        tokio::task::spawn_blocking(move || transport.send_email(&email)).await?
    }
}
