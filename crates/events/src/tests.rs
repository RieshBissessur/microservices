use super::*;

#[test]
fn password_reset_event_round_trips_through_json() {
    let event = Event::password_reset("alice", "alice@example.com", "1234");
    let raw = event.to_json().unwrap();
    let parsed = Event::from_json(&raw).unwrap();
    assert_eq!(parsed, event);
    assert_eq!(parsed.event_type, EventType::UserPasswordResetRequested);
    assert_eq!(parsed.payload.otp.as_deref(), Some("1234"));
}

#[test]
fn login_event_serializes_empty_payload() {
    let event = Event::login("bob", "bob@example.com");
    let raw = event.to_json().unwrap();
    assert!(raw.contains("\"payload\":{}"), "raw={raw}");
}

#[test]
fn unknown_event_type_fails_to_parse() {
    let raw = r#"{
        "event_id": "00000000-0000-4000-8000-000000000000",
        "event_type": "user.something_else",
        "occurred_at": "2026-09-20T12:00:00Z",
        "username": "alice",
        "email": "alice@example.com",
        "payload": {}
    }"#;
    assert!(matches!(Event::from_json(raw), Err(EventError::Json(_))));
}

#[test]
fn event_type_serializes_to_contract_strings() {
    assert_eq!(
        serde_json::to_string(&EventType::UserLogin).unwrap(),
        "\"user.login\""
    );
    assert_eq!(
        serde_json::to_string(&EventType::UserPasswordResetRequested).unwrap(),
        "\"user.password_reset_requested\""
    );
}

#[test]
fn variables_include_otp_only_when_present() {
    let reset = Event::password_reset("alice", "alice@example.com", "9999");
    let vars = variables_for(&reset);
    assert_eq!(vars.get("otp").map(String::as_str), Some("9999"));

    let login = Event::login("alice", "alice@example.com");
    assert!(!variables_for(&login).contains_key("otp"));
}

#[test]
fn new_event_carries_current_schema_version() {
    let event = Event::login("alice", "alice@example.com");
    assert_eq!(event.schema_version, SCHEMA_VERSION);
    assert!(event.validate().is_ok());
    assert!(event.to_json().unwrap().contains("\"schema_version\":1"));
}

#[test]
fn missing_schema_version_defaults_to_current() {
    let raw = r#"{
        "event_id": "00000000-0000-4000-8000-000000000000",
        "event_type": "user.login",
        "occurred_at": "2026-09-20T12:00:00Z",
        "username": "alice",
        "email": "alice@example.com",
        "payload": {}
    }"#;
    let event = Event::from_json(raw).unwrap();
    assert_eq!(event.schema_version, SCHEMA_VERSION);
}

#[test]
fn newer_schema_version_fails_validation() {
    let raw = r#"{
        "schema_version": 2,
        "event_id": "00000000-0000-4000-8000-000000000000",
        "event_type": "user.login",
        "occurred_at": "2026-09-20T12:00:00Z",
        "username": "alice",
        "email": "alice@example.com",
        "payload": {}
    }"#;
    let event = Event::from_json(raw).unwrap();
    assert!(matches!(
        event.validate(),
        Err(EventError::UnsupportedSchema {
            got: 2,
            supported: SCHEMA_VERSION
        })
    ));
}
