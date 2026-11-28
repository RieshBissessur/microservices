use subtle::ConstantTimeEq;

/// Compare two secrets in constant time. Session keys and OTP codes have a fixed length, so only the length is observable.
pub fn secrets_equal(a: &str, b: &str) -> bool {
    a.as_bytes().ct_eq(b.as_bytes()).into()
}

#[cfg(test)]
mod tests;
