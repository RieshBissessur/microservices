//! Request, response and rejection types for the auth routes.

use serde::{Deserialize, Serialize};
use warp::Rejection;

/// Body of `POST /reset_request`.
#[derive(Debug, Deserialize, Serialize)]
pub struct RequestPassword {
    /// Email address of the account to reset.
    pub email: String,
}

/// Body of `POST /check_otp`.
#[derive(Debug, Deserialize, Serialize)]
pub struct OTPSubmit {
    /// The one-time code from the reset email.
    pub otp: String,
    /// Email address of the account being reset.
    pub email: String,
    /// The new password to set when the code is valid.
    pub password: String,
}

/// Body of `POST /login`.
#[derive(Debug, Deserialize, Serialize)]
pub struct LoginRequest {
    /// Username or email address.
    pub username: String,
    /// Plain-text password.
    pub password: String,
    /// The client's app version, checked against the minimum supported version.
    pub version: f32,
}

/// Response of `POST /login` and `POST /register`.
#[derive(Debug, Deserialize, Serialize)]
pub struct LoginResponse {
    /// Session key for later requests. Empty after registration.
    pub session_key: String,
    /// Normalized username.
    pub username: String,
}

/// Body of `POST /user_data`.
#[derive(Debug, Deserialize, Serialize)]
pub struct UserDataRequest {
    /// Session key returned by login.
    pub session_key: String,
    /// Username of the account to read.
    pub username: String,
}

/// Body of `POST /register`.
#[derive(Debug, Deserialize, Serialize, Clone)]
pub struct RegisterUser {
    /// Requested username.
    pub username: String,
    /// Email address for the account.
    pub email: String,
    /// Plain-text password, hashed before storage.
    pub password: String,
}

/// Account details returned by `POST /user_data` and `POST /update_user_data`.
#[derive(Debug, Deserialize, Serialize)]
pub struct UserData {
    /// Normalized username.
    pub username: String,
    /// Email address, when the caller is authenticated.
    pub email: Option<String>,
    /// Avatar URL, if set.
    pub avatar: Option<String>,
}

/// Body of `POST /update_user_data`.
#[derive(Debug, Deserialize, Serialize)]
pub struct UserDataUpdate {
    /// Current username, used to find the account.
    pub username: String,
    /// New username, if changing it.
    pub new_username: Option<String>,
    /// New email address, if changing it.
    pub email: Option<String>,
    /// New avatar URL, if changing it.
    pub avatar: Option<String>,
    /// Session key returned by login.
    pub session_key: String,
}

/// A request was rejected with a message that is safe to show the client.
#[derive(Debug)]
pub struct CustomRejection(pub String);

impl warp::reject::Reject for CustomRejection {}

/// Hashing capacity is exhausted, so the request was refused.
#[derive(Debug)]
pub struct Busy;

impl warp::reject::Reject for Busy {}

/// Build a rejection carrying a client-safe message.
pub fn bad(message: impl Into<String>) -> Rejection {
    warp::reject::custom(CustomRejection(message.into()))
}

/// Log an internal error and build a rejection with a generic message.
///
/// The underlying error is logged, never returned to the client.
pub fn internal<E: std::fmt::Display>(err: E) -> Rejection {
    tracing::error!("internal error: {err}");
    warp::reject::custom(CustomRejection("Internal Error01".to_string()))
}
