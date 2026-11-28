use super::*;

#[test]
fn otp_is_four_digits_long_and_numeric() {
    for _ in 0..100 {
        let otp = generate_otp();
        assert_eq!(otp.len(), 4);
        assert!(otp.chars().all(|c| c.is_ascii_digit()), "otp={otp}");
    }
}

#[test]
fn expiry_adds_ttl_to_now() {
    let now = NaiveDateTime::parse_from_str("2026-01-01 12:00:00", "%Y-%m-%d %H:%M:%S").unwrap();
    assert_eq!(
        expires_at(now, 120),
        NaiveDateTime::parse_from_str("2026-01-01 14:00:00", "%Y-%m-%d %H:%M:%S").unwrap()
    );
}
