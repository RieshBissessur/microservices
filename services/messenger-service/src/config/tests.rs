use super::*;

#[test]
fn required_returns_missing_for_unset_variable() {
    assert_eq!(
        required("MESSENGER_TEST_REQUIRED_UNSET"),
        Err(ConfigError::Missing("MESSENGER_TEST_REQUIRED_UNSET"))
    );
}

#[test]
fn parsed_or_uses_default_when_unset() {
    assert_eq!(
        parsed_or::<u16>("MESSENGER_TEST_PORT_UNSET", 3031),
        Ok(3031)
    );
}

#[test]
fn optional_parsed_returns_none_when_unset() {
    assert_eq!(optional_parsed::<u16>("MESSENGER_TEST_OPT_UNSET"), Ok(None));
}

#[test]
fn optional_parsed_reads_a_valid_value() {
    env::set_var("MESSENGER_TEST_OPT_VALID", "2525");
    assert_eq!(
        optional_parsed::<u16>("MESSENGER_TEST_OPT_VALID"),
        Ok(Some(2525))
    );
}

#[test]
fn optional_parsed_rejects_a_non_numeric_value() {
    env::set_var("MESSENGER_TEST_OPT_BAD", "not-a-port");
    assert_eq!(
        optional_parsed::<u16>("MESSENGER_TEST_OPT_BAD"),
        Err(ConfigError::Invalid {
            key: "MESSENGER_TEST_OPT_BAD",
            value: "not-a-port".to_string(),
        })
    );
}

#[test]
fn parsed_or_rejects_an_out_of_range_value() {
    env::set_var("MESSENGER_TEST_PORT_RANGE", "70000");
    assert!(matches!(
        parsed_or::<u16>("MESSENGER_TEST_PORT_RANGE", 3031),
        Err(ConfigError::Invalid { .. })
    ));
}
