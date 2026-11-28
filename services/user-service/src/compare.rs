use subtle::ConstantTimeEq;

/// Compare two secrets in constant time. Session keys and OTP codes have a fixed length, so only the length is observable.
pub fn secrets_equal(a: &str, b: &str) -> bool {
    a.as_bytes().ct_eq(b.as_bytes()).into()
}

#[cfg(test)]
mod tests {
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
}
