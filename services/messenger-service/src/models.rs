use serde::{Deserialize, Serialize};
use std::collections::HashMap;

/// Request body for `POST /send`.
#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct SendRequest {
    /// Event type, for example `user.login`.
    pub event_type: String,
    /// Recipient address.
    pub to: String,
    /// Template variables, by placeholder name.
    #[serde(default)]
    pub variables: HashMap<String, String>,
    /// Optional idempotency key; generated when omitted.
    #[serde(default)]
    pub event_id: Option<String>,
}

/// Response body for `POST /send`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SendResponse {
    /// The event id the message was recorded under.
    pub event_id: String,
    /// Outcome: `sent`, `failed` or `duplicate`.
    pub status: String,
    /// Provider that handled the message, when one was routed.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub provider: Option<String>,
    /// Failure detail, when there is one.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
}

/// Rejection used to surface handler errors as 4xx/5xx.
#[derive(Debug)]
pub struct MessageRejection(pub String);

impl warp::reject::Reject for MessageRejection {}
