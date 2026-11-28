use chrono::NaiveDateTime;
use sqlx::FromRow;

/// Row of the `users` table.
#[derive(Debug, Clone, FromRow)]
pub struct UserRow {
    /// Primary key.
    pub id: u64,
    /// Public identifier, a UUID v4.
    pub guid: String,
    /// Normalized username.
    pub username: String,
    /// Normalized email address.
    pub email: String,
    /// Argon2id PHC string.
    pub password_hash: String,
    /// Avatar URL, if set.
    pub avatar: Option<String>,
    /// Time of the most recent successful login.
    pub last_logged_in: Option<NaiveDateTime>,
}

/// Row of the `sessions` table (one per user).
#[derive(Debug, Clone, FromRow)]
pub struct SessionRow {
    /// Random 32-character session key.
    pub session_key: String,
    /// Owner of the session.
    pub user_id: u64,
}

/// Row of the `password_reset_otps` table.
#[derive(Debug, Clone, FromRow)]
pub struct OtpRow {
    /// Owner of the code.
    pub user_id: u64,
    /// The four-digit code.
    pub code: String,
    /// Time after which the code is rejected.
    pub expires_at: NaiveDateTime,
}

/// A pending outbox event, written transactionally with a state change.
#[derive(Debug, Clone)]
pub struct NewOutbox<'a> {
    /// Unique event id, used for idempotency downstream.
    pub event_id: &'a str,
    /// Kafka topic to publish to.
    pub topic: &'a str,
    /// Serialized event body.
    pub payload: &'a serde_json::Value,
}

/// Row of the `outbox` table.
#[derive(Debug, Clone, FromRow)]
pub struct OutboxRow {
    /// Primary key, used to mark the row published.
    pub id: u64,
    /// Unique event id.
    pub event_id: String,
    /// Kafka topic to publish to.
    pub topic: String,
    /// Serialized event body.
    pub payload: serde_json::Value,
}
