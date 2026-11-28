use super::*;

#[test]
fn equal_secrets_match() {
    assert!(secrets_equal("abcd1234", "abcd1234"));
}

#[test]
fn differing_secrets_do_not_match() {
    assert!(!secrets_equal("abcd1234", "abcd1235"));
    assert!(!secrets_equal("abcd1234", "Abcd1234"));
}

#[test]
fn different_lengths_do_not_match() {
    assert!(!secrets_equal("abcd", "abcd1234"));
    assert!(!secrets_equal("", "x"));
}

#[test]
fn empty_secrets_match_only_each_other() {
    assert!(secrets_equal("", ""));
}
