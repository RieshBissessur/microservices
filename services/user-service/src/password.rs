use std::sync::OnceLock;

use argon2::password_hash::{
    rand_core::OsRng, PasswordHash, PasswordHasher, PasswordVerifier, SaltString,
};
use argon2::Argon2;

/// Hash a password (Argon2id, salted PHC string).
///
/// # Errors
///
/// Returns an error if the operation fails. See the error type for details.
pub fn hash_password(password: &str) -> Result<String, argon2::password_hash::Error> {
    let salt = SaltString::generate(&mut OsRng);
    Ok(Argon2::default()
        .hash_password(password.as_bytes(), &salt)?
        .to_string())
}

static DUMMY_HASH: OnceLock<String> = OnceLock::new();

/// Placeholder hash, computed once with the same Argon2 parameters as real hashes.
fn dummy_hash() -> &'static str {
    DUMMY_HASH.get_or_init(|| hash_password("dummy-password-never-matches").unwrap_or_default())
}

/// Verify against the placeholder hash. Always returns `false`.
fn verify_against_dummy(password: &str) -> bool {
    if let Ok(parsed) = PasswordHash::new(dummy_hash()) {
        // The outcome is discarded: this call exists only to spend the same work as a real verification.
        let _ = Argon2::default().verify_password(password.as_bytes(), &parsed);
    }
    false
}

/// Verify a password against a stored Argon2 PHC hash. A malformed stored hash counts as a failed verification.
pub fn verify_password(password: &str, stored_hash: &str) -> bool {
    match PasswordHash::new(stored_hash) {
        Ok(parsed) => Argon2::default()
            .verify_password(password.as_bytes(), &parsed)
            .is_ok(),
        Err(_) => verify_against_dummy(password),
    }
}

/// Verify a password for a lookup that may have found no account (`None`). Always returns `false` when there is no hash.
pub fn verify_for_account(password: &str, stored_hash: Option<&str>) -> bool {
    match stored_hash {
        Some(stored) => verify_password(password, stored),
        None => verify_against_dummy(password),
    }
}

/// Compute the placeholder hash at startup.
pub fn warm_up() {
    dummy_hash();
}

#[cfg(test)]
mod tests;
