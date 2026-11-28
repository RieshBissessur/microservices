//! Injection-safe `SELECT` builder for simple queries.

use crate::bind::Bind;

/// Sort direction for [`Select::order_by`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Direction {
    /// Smallest first.
    Asc,
    /// Largest first.
    Desc,
}

impl Direction {
    fn as_sql(self) -> &'static str {
        match self {
            Direction::Asc => "ASC",
            Direction::Desc => "DESC",
        }
    }
}

/// Rejected builder input.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum QueryError {
    /// Identifier is not a plain `[A-Za-z_][A-Za-z0-9_]*`.
    #[error("invalid SQL identifier: {0:?}")]
    InvalidIdentifier(String),
    /// `WHERE IN` with no values.
    #[error("WHERE IN on {0:?} has no values")]
    EmptyWhereIn(String),
}

/// Lets `build()?` work in functions returning `sqlx::Error`.
impl From<QueryError> for sqlx::Error {
    fn from(error: QueryError) -> Self {
        sqlx::Error::Configuration(Box::new(error))
    }
}

/// Injection-safe `SELECT` builder: values become binds, identifiers are
/// validated. Simple selects only — joins/writes stay as plain SQL.
#[derive(Debug, Clone)]
pub struct Select {
    table: String,
    columns: Vec<String>,
    conditions: Vec<String>,
    binds: Vec<Bind>,
    order: Option<(String, Direction)>,
    limit: Option<u32>,
    offset: Option<u32>,
    errors: Vec<QueryError>,
}

impl Select {
    /// Start a `SELECT`; identifiers are validated at `build()`.
    pub fn new(table: &str, columns: &[&str]) -> Self {
        let mut select = Self {
            table: table.to_string(),
            columns: columns.iter().map(|c| c.to_string()).collect(),
            conditions: Vec::new(),
            binds: Vec::new(),
            order: None,
            limit: None,
            offset: None,
            errors: Vec::new(),
        };
        select.check_identifier(table);
        for column in columns {
            select.check_identifier(column);
        }
        select
    }

    /// `WHERE column = ?`
    pub fn where_eq(mut self, column: &str, value: impl Into<Bind>) -> Self {
        self.push_condition("AND", column, "=", value.into());
        self
    }

    /// `OR column = ?` (first condition still becomes the `WHERE` clause).
    pub fn or_where_eq(mut self, column: &str, value: impl Into<Bind>) -> Self {
        self.push_condition("OR", column, "=", value.into());
        self
    }

    /// `AND column < ?`
    pub fn where_lt(mut self, column: &str, value: impl Into<Bind>) -> Self {
        self.push_condition("AND", column, "<", value.into());
        self
    }

    /// `WHERE column IS NULL`
    pub fn where_is_null(mut self, column: &str) -> Self {
        self.check_identifier(column);
        let prefix = self.joiner();
        self.conditions.push(format!("{prefix} {column} IS NULL"));
        self
    }

    /// `AND column IN (?, ?, ...)` — one bind per value.
    pub fn where_in<I, V>(mut self, column: &str, values: I) -> Self
    where
        I: IntoIterator<Item = V>,
        V: Into<Bind>,
    {
        self.check_identifier(column);
        let values: Vec<Bind> = values.into_iter().map(Into::into).collect();
        if values.is_empty() {
            self.errors
                .push(QueryError::EmptyWhereIn(column.to_string()));
            return self;
        }
        let placeholders = vec!["?"; values.len()].join(", ");
        let prefix = self.joiner();
        self.conditions
            .push(format!("{prefix} {column} IN ({placeholders})"));
        self.binds.extend(values);
        self
    }

    /// `ORDER BY column ASC|DESC`
    pub fn order_by(mut self, column: &str, direction: Direction) -> Self {
        self.check_identifier(column);
        self.order = Some((column.to_string(), direction));
        self
    }

    /// `LIMIT n`
    pub fn limit(mut self, limit: u32) -> Self {
        self.limit = Some(limit);
        self
    }

    /// `OFFSET n` (only rendered when set).
    pub fn offset(mut self, offset: u32) -> Self {
        self.offset = Some(offset);
        self
    }

    /// Render the SQL text and its bind values.
    ///
    /// # Errors
    ///
    /// Returns the first [`QueryError`] recorded while building: an invalid
    /// identifier, or a `WHERE IN` with no values.
    pub fn build(self) -> Result<(String, Vec<Bind>), QueryError> {
        if let Some(error) = self.errors.into_iter().next() {
            return Err(error);
        }

        let mut sql = format!("SELECT {} FROM {}", self.columns.join(", "), self.table);
        for condition in &self.conditions {
            sql.push(' ');
            sql.push_str(condition);
        }
        if let Some((column, direction)) = &self.order {
            sql.push_str(&format!(" ORDER BY {column} {}", direction.as_sql()));
        }
        if let Some(limit) = self.limit {
            sql.push_str(&format!(" LIMIT {limit}"));
        }
        if let Some(offset) = self.offset {
            sql.push_str(&format!(" OFFSET {offset}"));
        }
        Ok((sql, self.binds))
    }

    fn push_condition(&mut self, joiner: &str, column: &str, operator: &str, bind: Bind) {
        self.check_identifier(column);
        let prefix = if self.conditions.is_empty() {
            "WHERE"
        } else {
            joiner
        };
        self.conditions
            .push(format!("{prefix} {column} {operator} ?"));
        self.binds.push(bind);
    }

    fn joiner(&self) -> &'static str {
        if self.conditions.is_empty() {
            "WHERE"
        } else {
            "AND"
        }
    }

    fn check_identifier(&mut self, identifier: &str) {
        let valid = !identifier.is_empty()
            && identifier.starts_with(|c: char| c.is_ascii_alphabetic() || c == '_')
            && identifier
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '_');
        if !valid {
            self.errors
                .push(QueryError::InvalidIdentifier(identifier.to_string()));
        }
    }
}

#[cfg(test)]
mod tests;
