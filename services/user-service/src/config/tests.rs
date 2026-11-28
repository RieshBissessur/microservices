use super::*;

#[test]
fn required_returns_missing_for_unset_variable() {
    assert_eq!(
        required("USER_TEST_REQUIRED_UNSET"),
        Err(ConfigError::Missing("USER_TEST_REQUIRED_UNSET"))
    );
}

#[test]
fn parsed_or_uses_default_when_unset() {
    assert_eq!(parsed_or::<u16>("USER_TEST_PORT_UNSET", 3030), Ok(3030));
}

#[test]
fn optional_parsed_returns_none_when_unset() {
    assert_eq!(optional_parsed::<i64>("USER_TEST_OPT_UNSET"), Ok(None));
}

#[test]
fn optional_parsed_reads_a_valid_value() {
    env::set_var("USER_TEST_OPT_VALID", "120");
    assert_eq!(optional_parsed::<i64>("USER_TEST_OPT_VALID"), Ok(Some(120)));
}

#[test]
fn optional_parsed_rejects_a_non_numeric_value() {
    env::set_var("USER_TEST_OPT_BAD", "soon");
    assert_eq!(
        optional_parsed::<i64>("USER_TEST_OPT_BAD"),
        Err(ConfigError::Invalid {
            key: "USER_TEST_OPT_BAD",
            value: "soon".to_string(),
        })
    );
}

#[test]
fn parsed_or_rejects_an_out_of_range_port() {
    env::set_var("USER_TEST_PORT_RANGE", "70000");
    assert!(matches!(
        parsed_or::<u16>("USER_TEST_PORT_RANGE", 3030),
        Err(ConfigError::Invalid { .. })
    ));
}
