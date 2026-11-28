//! Placeholder rendering for provider message templates.

use std::collections::HashMap;

/// Errors from rendering a template.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum RenderError {
    /// The template uses a placeholder that has no value.
    #[error("missing template variable: {0}")]
    MissingVariable(String),
}

/// Replace `{{name}}` placeholders; an unknown name is an error, never blanked.
/// Render a template by substituting `{{name}}` placeholders.
///
/// # Errors
///
/// Returns [`RenderError::MissingVariable`] if a placeholder has no value.
pub fn render(template: &str, vars: &HashMap<String, String>) -> Result<String, RenderError> {
    let mut out = String::with_capacity(template.len());
    let mut rest = template;

    while let Some((before, after)) = rest.split_once("{{") {
        out.push_str(before);
        let Some((key, tail)) = after.split_once("}}") else {
            // No closing braces; treat the remainder literally.
            out.push_str("{{");
            out.push_str(after);
            return Ok(out);
        };
        let key = key.trim();
        match vars.get(key) {
            Some(value) => out.push_str(value),
            None => return Err(RenderError::MissingVariable(key.to_string())),
        }
        rest = tail;
    }

    out.push_str(rest);
    Ok(out)
}

#[cfg(test)]
mod tests;
