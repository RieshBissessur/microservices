use super::*;

#[test]
fn older_version_is_rejected() {
    assert!(!version_supported(0.0, 0.1));
    assert!(!version_supported(0.099, 0.1));
}

#[test]
fn equal_or_newer_version_is_accepted() {
    assert!(version_supported(0.1, 0.1));
    assert!(version_supported(1.0, 0.1));
}
