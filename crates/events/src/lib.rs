//! Shared Kafka event contract for the `user-events` topic.
//!
//! ```json
//! { "schema_version": 1, "event_id": "<uuid v4>", "event_type": "user.login",
//!   "occurred_at": "2026-09-20T12:00:00Z",
//!   "username": "alice", "email": "alice@example.com",
//!   "payload": { "otp": "1234" } }
//! ```

use chrono::Utc;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

#[cfg(test)]
mod tests;

/// Kafka topic carrying user lifecycle events.
pub const USER_EVENTS_TOPIC: &str = "user-events";

/// Consumer group used by the messenger service.
pub const MESSENGER_CONSUMER_GROUP: &str = "messenger-service";

/// Current event schema version. Consumers reject newer, unknown versions.
pub const SCHEMA_VERSION: u8 = 1;

/// Errors from encoding, decoding or validating an [`Event`].
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum EventError {
    /// The event was produced by a schema newer than this build supports.
    #[error("unsupported event schema_version {got} (this build supports up to {supported})")]
    UnsupportedSchema {
        /// The schema version found in the event.
        got: u8,
        /// The highest schema version this build supports.
        supported: u8,
    },
    /// The text is not a valid event, or the event could not be encoded.
    #[error("invalid event JSON: {0}")]
    Json(#[from] serde_json::Error),
}

fn default_schema_version() -> u8 {
    SCHEMA_VERSION
}

/// Known event types. Deserialization rejects anything else.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum EventType {
    /// A successful login.
    #[serde(rename = "user.login")]
    UserLogin,
    /// A password reset was requested; the payload carries the OTP.
    #[serde(rename = "user.password_reset_requested")]
    UserPasswordResetRequested,
}

impl EventType {
    /// The contract string for this event type, as it appears on the wire.
    pub fn as_str(&self) -> &'static str {
        match self {
            EventType::UserLogin => "user.login",
            EventType::UserPasswordResetRequested => "user.password_reset_requested",
        }
    }
}

/// Event payload. `otp` is only present for password-reset events.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct EventPayload {
    /// One-time code, present only on password-reset events.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub otp: Option<String>,
}

/// A single event published to the broker.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Event {
    /// Envelope schema version; absent in older messages → treated as current.
    #[serde(default = "default_schema_version")]
    pub schema_version: u8,
    /// Unique id, used by consumers for idempotency.
    pub event_id: String,
    /// What happened.
    pub event_type: EventType,
    /// RFC 3339 timestamp of creation.
    pub occurred_at: String,
    /// Username of the account the event concerns.
    pub username: String,
    /// Email address of the account the event concerns.
    pub email: String,
    /// Event-specific data.
    #[serde(default)]
    pub payload: EventPayload,
}

impl Event {
    /// Build a new event with a fresh id and the current time.
    pub fn new(
        event_type: EventType,
        username: impl Into<String>,
        email: impl Into<String>,
        payload: EventPayload,
    ) -> Self {
        Self {
            schema_version: SCHEMA_VERSION,
            event_id: Uuid::new_v4().to_string(),
            event_type,
            occurred_at: Utc::now().to_rfc3339(),
            username: username.into(),
            email: email.into(),
            payload,
        }
    }

    /// Check that this build can handle the event's schema version.
    ///
    /// # Errors
    ///
    /// Returns [`EventError::UnsupportedSchema`] when `schema_version` is newer
    /// than [`SCHEMA_VERSION`].
    pub fn validate(&self) -> Result<(), EventError> {
        if self.schema_version > SCHEMA_VERSION {
            Err(EventError::UnsupportedSchema {
                got: self.schema_version,
                supported: SCHEMA_VERSION,
            })
        } else {
            Ok(())
        }
    }

    /// Build a login event with an empty payload.
    pub fn login(username: impl Into<String>, email: impl Into<String>) -> Self {
        Self::new(
            EventType::UserLogin,
            username,
            email,
            EventPayload::default(),
        )
    }

    /// Build a password-reset event that carries the one-time code.
    pub fn password_reset(
        username: impl Into<String>,
        email: impl Into<String>,
        otp: impl Into<String>,
    ) -> Self {
        Self::new(
            EventType::UserPasswordResetRequested,
            username,
            email,
            EventPayload {
                otp: Some(otp.into()),
            },
        )
    }

    /// Encode the event as JSON.
    ///
    /// # Errors
    ///
    /// Returns [`EventError::Json`] if serialization fails.
    pub fn to_json(&self) -> Result<String, EventError> {
        Ok(serde_json::to_string(self)?)
    }

    /// Decode an event from JSON. Does not check the schema version; call
    /// [`Event::validate`] for that.
    ///
    /// # Errors
    ///
    /// Returns [`EventError::Json`] if `raw` is not a valid event.
    pub fn from_json(raw: &str) -> Result<Self, EventError> {
        Ok(serde_json::from_str(raw)?)
    }
}

/// Build the template variables for rendering a provider message.
pub fn variables_for(event: &Event) -> std::collections::HashMap<String, String> {
    let mut vars = std::collections::HashMap::new();
    vars.insert("username".to_string(), event.username.clone());
    vars.insert("email".to_string(), event.email.clone());
    if let Some(otp) = &event.payload.otp {
        vars.insert("otp".to_string(), otp.clone());
    }
    vars
}
