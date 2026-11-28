use std::sync::OnceLock;

use argon2::password_hash::{
    rand_core::OsRng, PasswordHash, PasswordHasher, PasswordVerifier, SaltString,
};
use argon2::Argon2;

/// Hash a password (Argon2id, salted PHC string).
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
    let _ = dummy_hash();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hash_is_argon2id_phc() {
        let hash = hash_password("hunter2").unwrap();
        assert!(hash.starts_with("$argon2id$"), "hash={hash}");
    }

    #[test]
    fn verifies_correct_password() {
        let hash = hash_password("hunter2").unwrap();
        assert!(verify_password("hunter2", &hash));
    }

    #[test]
    fn rejects_wrong_password_and_garbage_hash() {
        let hash = hash_password("hunter2").unwrap();
        assert!(!verify_password("wrong", &hash));
        assert!(!verify_password("hunter2", "not-a-valid-hash"));
    }

    #[test]
    fn salts_are_random() {
        assert_ne!(
            hash_password("same").unwrap(),
            hash_password("same").unwrap()
        );
    }

    #[test]
    fn dummy_hash_is_a_real_argon2id_hash() {
        assert!(dummy_hash().starts_with("$argon2id$"));
        assert!(PasswordHash::new(dummy_hash()).is_ok());
    }

    #[test]
    fn dummy_hash_uses_the_same_parameters_as_real_hashes() {
        let real = hash_password("anything").unwrap();
        let real = PasswordHash::new(&real).unwrap();
        let dummy = PasswordHash::new(dummy_hash()).unwrap();
        for name in ["m", "t", "p"] {
            assert_eq!(
                real.params.get_decimal(name),
                dummy.params.get_decimal(name),
                "argon2 parameter {name} must match"
            );
        }
    }

    #[test]
    fn unknown_account_never_verifies_even_with_the_dummy_password() {
        assert!(!verify_for_account("anything", None));
        assert!(!verify_for_account("dummy-password-never-matches", None));
    }

    #[test]
    fn known_account_verifies_through_the_account_path() {
        let hash = hash_password("hunter2").unwrap();
        assert!(verify_for_account("hunter2", Some(&hash)));
        assert!(!verify_for_account("wrong", Some(&hash)));
    }
}
