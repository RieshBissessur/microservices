//! SendGrid v3 HTTP provider.

use std::collections::HashMap;

use async_trait::async_trait;
use serde::Serialize;
use std::time::Duration;

use crate::db::{ProviderRow, SendgridFormatRow};
use crate::provider::{MessageSender, SendError};

/// Limit on establishing a connection to SendGrid.
const CONNECT_TIMEOUT: Duration = Duration::from_secs(5);
/// Limit on one complete SendGrid request.
const REQUEST_TIMEOUT: Duration = Duration::from_secs(10);

/// Default sender when the provider config does not set `from_email`.
const DEFAULT_FROM_EMAIL: &str = "no-reply@pattern-shop.local";

#[derive(Debug, Serialize)]
struct SendGridEmail {
    personalizations: Vec<Personalization>,
    from: EmailAddress,
    template_id: String,
}

#[derive(Debug, Serialize)]
struct Personalization {
    to: Vec<EmailAddress>,
    dynamic_template_data: HashMap<String, String>,
}

#[derive(Debug, Serialize)]
struct EmailAddress {
    email: String,
}

/// SendGrid v3 HTTP provider. Endpoints and keys come from the provider row.
pub struct SendgridSender {
    /// HTTP client used for every request.
    pub client: reqwest::Client,
    /// API base URL, without the `/v3/mail/send` path.
    pub base_url: String,
    /// Bearer token for the API. Empty means the provider is disabled.
    pub api_key: String,
    /// Sender address on every message.
    pub from_email: String,
    /// SendGrid dynamic template id.
    pub template_id: String,
    /// placeholder (template key) -> variable name
    pub dynamic_fields: HashMap<String, String>,
}

impl SendgridSender {
    /// Build a sender from a provider row and its format row.
    ///
    /// The API key comes from the `api_key` config field (tests) or from the
    /// environment variable named by `api_key_env`.
    ///
    /// # Errors
    ///
    /// Returns [`SendError::ConfigJson`] if the format's `dynamic_fields` is not
    /// a string map.
    pub fn from_provider(
        provider: &ProviderRow,
        format: &SendgridFormatRow,
        default_base_url: &str,
    ) -> Result<Self, SendError> {
        let cfg = &provider.config;

        let base_url = cfg
            .get("base_url")
            .and_then(|v| v.as_str())
            .unwrap_or(default_base_url)
            .to_string();

        let from_email = cfg
            .get("from_email")
            .and_then(|v| v.as_str())
            .unwrap_or(DEFAULT_FROM_EMAIL)
            .to_string();

        let api_key = if let Some(key) = cfg.get("api_key").and_then(|v| v.as_str()) {
            key.to_string()
        } else if let Some(env_name) = cfg.get("api_key_env").and_then(|v| v.as_str()) {
            std::env::var(env_name).unwrap_or_default()
        } else {
            String::new()
        };

        let dynamic_fields = serde_json::from_value(format.dynamic_fields.clone())?;

        Ok(Self {
            client: reqwest::Client::builder()
                .connect_timeout(CONNECT_TIMEOUT)
                .timeout(REQUEST_TIMEOUT)
                .build()?,
            base_url,
            api_key,
            from_email,
            template_id: format.template_id.clone(),
            dynamic_fields,
        })
    }

    fn disabled(&self) -> bool {
        let key = self.api_key.trim();
        key.is_empty() || key == "API_KEY"
    }
}

#[async_trait]
impl MessageSender for SendgridSender {
    async fn send(&self, to: &str, variables: &HashMap<String, String>) -> Result<(), SendError> {
        if self.disabled() {
            return Err(SendError::NotConfigured {
                provider: "sendgrid",
            });
        }

        let mut dynamic_template_data = HashMap::new();
        for (placeholder, variable) in &self.dynamic_fields {
            let value = variables.get(variable).cloned().unwrap_or_default();
            dynamic_template_data.insert(placeholder.clone(), value);
        }

        let payload = SendGridEmail {
            personalizations: vec![Personalization {
                to: vec![EmailAddress {
                    email: to.to_string(),
                }],
                dynamic_template_data,
            }],
            from: EmailAddress {
                email: self.from_email.clone(),
            },
            template_id: self.template_id.clone(),
        };

        let url = format!("{}/v3/mail/send", self.base_url.trim_end_matches('/'));
        let response = self
            .client
            .post(url)
            .bearer_auth(&self.api_key)
            .json(&payload)
            .send()
            .await?;

        if !response.status().is_success() {
            return Err(SendError::ProviderStatus {
                provider: "sendgrid",
                status: response.status(),
            });
        }
        Ok(())
    }
}
