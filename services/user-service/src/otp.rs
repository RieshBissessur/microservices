use chrono::{Duration, NaiveDateTime};
use rand::Rng;

/// Generate a 4-digit numeric one-time password (leading zeros allowed).
pub fn generate_otp() -> String {
    (0..4)
        .map(|_| rand::thread_rng().gen_range(0..=9).to_string())
        .collect()
}

/// Expiry timestamp for a freshly generated OTP.
pub fn expires_at(now: NaiveDateTime, ttl_minutes: i64) -> NaiveDateTime {
    let delta = Duration::try_minutes(ttl_minutes).unwrap_or_else(Duration::zero);
    now + delta
}

#[cfg(test)]
mod tests;
