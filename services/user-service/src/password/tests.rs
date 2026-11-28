use super::*;

#[test]
fn hash_produces_argon2id_phc_string() {
    let hash = hash_password("hunter2").unwrap();
    assert!(hash.starts_with("$argon2id$"), "hash={hash}");
}

#[test]
fn verify_accepts_correct_password() {
    let hash = hash_password("hunter2").unwrap();
    assert!(verify_password("hunter2", &hash));
}

#[test]
fn verify_rejects_wrong_password_and_malformed_hash() {
    let hash = hash_password("hunter2").unwrap();
    assert!(!verify_password("wrong", &hash));
    assert!(!verify_password("hunter2", "not-a-valid-hash"));
}

#[test]
fn hash_uses_random_salt() {
    assert_ne!(
        hash_password("same").unwrap(),
        hash_password("same").unwrap()
    );
}

#[test]
fn dummy_hash_is_valid_argon2id_hash() {
    assert!(dummy_hash().starts_with("$argon2id$"));
    assert!(PasswordHash::new(dummy_hash()).is_ok());
}

#[test]
fn dummy_hash_matches_real_hash_parameters() {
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
fn unknown_account_rejects_dummy_password() {
    assert!(!verify_for_account("anything", None));
    assert!(!verify_for_account("dummy-password-never-matches", None));
}

#[test]
fn known_account_verifies_correct_password() {
    let hash = hash_password("hunter2").unwrap();
    assert!(verify_for_account("hunter2", Some(&hash)));
    assert!(!verify_for_account("wrong", Some(&hash)));
}
