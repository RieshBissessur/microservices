use sqlx::FromRow;

/// Row of the `providers` table.
#[derive(Debug, Clone, FromRow)]
pub struct ProviderRow {
    /// Primary key.
    pub id: u64,
    /// Provider name, for example `sendgrid`.
    pub name: String,
    /// Whether the provider may send messages.
    pub enabled: bool,
    /// Non-secret provider config; secrets are referenced by env-var name.
    pub config: serde_json::Value,
}

/// Row of the `format_sendgrid` table.
#[derive(Debug, Clone, FromRow)]
pub struct SendgridFormatRow {
    /// Owning provider.
    pub provider_id: u64,
    /// SendGrid dynamic template id.
    pub template_id: String,
    /// Placeholder (template key) -> variable name.
    pub dynamic_fields: serde_json::Value,
}

/// Row of the `format_smtp` table.
#[derive(Debug, Clone, FromRow)]
pub struct SmtpFormatRow {
    /// Owning provider.
    pub provider_id: u64,
    /// Subject template with `{{name}}` placeholders.
    pub subject_template: String,
    /// Body template with `{{name}}` placeholders.
    pub body_template: String,
}
