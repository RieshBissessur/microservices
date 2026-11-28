use super::*;

#[test]
fn normalize_lowercases_ascii() {
    assert_eq!(normalize("Alice"), "alice");
    assert_eq!(normalize("ALICE@Example.COM"), "alice@example.com");
}

#[test]
fn normalize_leaves_lowercase_unchanged() {
    assert_eq!(normalize("alice"), "alice");
}
