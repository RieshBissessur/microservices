//! Shared helpers for the cross-service e2e tests.

use serde_json::Value;
use std::time::{Duration, Instant};

/// Errors from the e2e helpers and tests.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum E2eError {
    /// Neither `E2E_DATABASE_URL` nor `MYSQL_ROOT_PASSWORD` is set.
    #[error("set E2E_DATABASE_URL or MYSQL_ROOT_PASSWORD (run `make env`)")]
    MissingDatabaseUrl,
    /// An HTTP call to a service or to mailpit failed.
    #[error("http request failed: {0}")]
    Http(#[from] reqwest::Error),
    /// A database query failed.
    #[error("database error: {0}")]
    Db(#[from] sqlx::Error),
    /// A response was missing a field the test relies on.
    #[error("response is missing {0}")]
    MissingField(&'static str),
    /// No email reached the recipient before the timeout.
    #[error("timed out after {secs}s waiting for an email to {to}")]
    Timeout {
        /// Recipient address that was being waited on.
        to: String,
        /// Seconds waited.
        secs: u64,
    },
    /// The email arrived but contained no one-time code.
    #[error("no OTP found in the email body")]
    NoOtp,
}

/// Result type for the e2e helpers and tests.
pub type E2eResult<T = ()> = Result<T, E2eError>;

/// Base URL of the user service.
pub fn user_service_url() -> String {
    std::env::var("USER_SERVICE_URL").unwrap_or_else(|_| "http://localhost:3030".into())
}

/// Base URL of the messenger service.
pub fn messenger_url() -> String {
    std::env::var("MESSENGER_URL").unwrap_or_else(|_| "http://localhost:3031".into())
}

/// Base URL of the mailpit API.
pub fn mailpit_url() -> String {
    std::env::var("MAILPIT_URL").unwrap_or_else(|_| "http://localhost:8025".into())
}

/// MySQL URL for the messenger database, used to inspect message rows.
///
/// # Errors
///
/// Returns [`E2eError::MissingDatabaseUrl`] when neither `E2E_DATABASE_URL` nor
/// `MYSQL_ROOT_PASSWORD` is set.
pub fn messenger_database_url() -> E2eResult<String> {
    if let Ok(url) = std::env::var("E2E_DATABASE_URL") {
        return Ok(url);
    }
    // Fall back to the local root password from the environment (.env / make).
    let password =
        std::env::var("MYSQL_ROOT_PASSWORD").map_err(|_| E2eError::MissingDatabaseUrl)?;
    Ok(format!(
        "mysql://root:{password}@127.0.0.1:3306/messenger_service"
    ))
}

/// Eight random hex characters, to keep test identities unique across runs.
pub fn unique_suffix() -> String {
    uuid::Uuid::new_v4()
        .simple()
        .to_string()
        .chars()
        .take(8)
        .collect()
}

/// Delete every message in mailpit so a test starts from an empty inbox.
///
/// # Errors
///
/// Returns [`E2eError::Http`] if mailpit cannot be reached.
pub async fn clear_mailpit(client: &reqwest::Client) -> E2eResult {
    client
        .delete(format!("{}/api/v1/messages", mailpit_url()))
        .send()
        .await?;
    Ok(())
}

/// All mailpit messages addressed to `to` (case-insensitive).
async fn messages_to(client: &reqwest::Client, to: &str) -> E2eResult<Vec<Value>> {
    let body: Value = client
        .get(format!("{}/api/v1/messages", mailpit_url()))
        .send()
        .await?
        .json()
        .await?;
    let to = to.to_lowercase();

    Ok(body
        .get("messages")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default()
        .into_iter()
        .filter(|message| {
            message["To"].as_array().is_some_and(|recipients| {
                recipients.iter().any(|r| {
                    r["Address"]
                        .as_str()
                        .is_some_and(|a| a.to_lowercase() == to)
                })
            })
        })
        .collect())
}

/// Fetch the plain-text body of a mailpit message by ID.
async fn message_text(client: &reqwest::Client, id: &str) -> E2eResult<String> {
    let body: Value = client
        .get(format!("{}/api/v1/message/{id}", mailpit_url()))
        .send()
        .await?
        .json()
        .await?;
    Ok(body
        .get("Text")
        .and_then(Value::as_str)
        .or_else(|| body.get("HTML").and_then(Value::as_str))
        .unwrap_or_default()
        .to_string())
}

/// Wait until at least one message addressed to `to` exists, and return its body.
///
/// # Errors
///
/// Returns [`E2eError::Timeout`] if no message arrives within `timeout_secs`,
/// or an HTTP error if mailpit cannot be queried.
pub async fn wait_for_message_text(
    client: &reqwest::Client,
    to: &str,
    timeout_secs: u64,
) -> E2eResult<String> {
    let deadline = Instant::now() + Duration::from_secs(timeout_secs);
    loop {
        let messages = messages_to(client, to).await?;
        if let Some(id) = messages.first().and_then(|m| m["ID"].as_str()) {
            let text = message_text(client, id).await?;
            if !text.is_empty() {
                return Ok(text);
            }
        }
        if Instant::now() >= deadline {
            return Err(E2eError::Timeout {
                to: to.to_string(),
                secs: timeout_secs,
            });
        }
        tokio::time::sleep(Duration::from_millis(500)).await;
    }
}

/// Count emails addressed to `to`.
///
/// # Errors
///
/// Returns an HTTP error if mailpit cannot be queried.
pub async fn count_messages_to(client: &reqwest::Client, to: &str) -> E2eResult<usize> {
    Ok(messages_to(client, to).await?.len())
}

/// Extract a 4-digit OTP from a message body. Prefers the text after "code is ",
/// then falls back to the first standalone 4-digit group.
pub fn extract_otp(text: &str) -> Option<String> {
    if let Some((_, rest)) = text.split_once("code is ") {
        let digits: String = rest.chars().take_while(|c| c.is_ascii_digit()).collect();
        if digits.len() >= 4 {
            return Some(digits.chars().take(4).collect());
        }
    }
    let mut run = String::new();
    for &b in text.as_bytes() {
        if b.is_ascii_digit() {
            run.push(char::from(b));
            if run.len() == 4 {
                return Some(run);
            }
        } else {
            run.clear();
        }
    }
    None
}
