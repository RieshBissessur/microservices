use super::*;

fn vars() -> HashMap<String, String> {
    let mut m = HashMap::new();
    m.insert("username".to_string(), "alice".to_string());
    m.insert("otp".to_string(), "1234".to_string());
    m
}

#[test]
fn render_substitutes_placeholders() {
    let out = render("Hi {{username}}, code {{ otp }}.", &vars()).unwrap();
    assert_eq!(out, "Hi alice, code 1234.");
}

#[test]
fn render_leaves_plain_text_unchanged() {
    assert_eq!(
        render("no placeholders", &vars()).unwrap(),
        "no placeholders"
    );
}

#[test]
fn render_missing_variable_returns_error() {
    assert_eq!(
        render("Hi {{nope}}", &vars()),
        Err(RenderError::MissingVariable("nope".to_string()))
    );
}
