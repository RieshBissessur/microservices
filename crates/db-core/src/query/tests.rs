use super::*;

const COLS: &[&str] = &["id", "username", "email"];

#[test]
fn select_without_filters_renders_plain_sql() {
    let (sql, binds) = Select::new("users", COLS).build().unwrap();
    assert_eq!(sql, "SELECT id, username, email FROM users");
    assert!(binds.is_empty());
}

#[test]
fn where_eq_binds_the_value() {
    let (sql, binds) = Select::new("users", COLS)
        .where_eq("username", "alice")
        .limit(1)
        .build()
        .unwrap();
    assert_eq!(
        sql,
        "SELECT id, username, email FROM users WHERE username = ? LIMIT 1"
    );
    assert_eq!(binds, vec![Bind::Text("alice".into())]);
}

#[test]
fn or_where_eq_joins_conditions_with_or() {
    let (sql, binds) = Select::new("users", COLS)
        .where_eq("username", "alice")
        .or_where_eq("email", "alice@example.com")
        .build()
        .unwrap();
    assert_eq!(
        sql,
        "SELECT id, username, email FROM users WHERE username = ? OR email = ?"
    );
    assert_eq!(
        binds,
        vec![
            Bind::Text("alice".into()),
            Bind::Text("alice@example.com".into())
        ]
    );
}

#[test]
fn where_in_expands_one_bind_per_value() {
    let (sql, binds) = Select::new("users", COLS)
        .where_in("id", [1u64, 2, 3])
        .order_by("id", Direction::Desc)
        .build()
        .unwrap();
    assert_eq!(
        sql,
        "SELECT id, username, email FROM users WHERE id IN (?, ?, ?) ORDER BY id DESC"
    );
    assert_eq!(binds, vec![Bind::UInt(1), Bind::UInt(2), Bind::UInt(3)]);
}

#[test]
fn where_is_null_and_offset_render() {
    let (sql, binds) = Select::new("outbox", &["id"])
        .where_is_null("published_at")
        .order_by("id", Direction::Asc)
        .limit(100)
        .offset(50)
        .build()
        .unwrap();
    assert_eq!(
        sql,
        "SELECT id FROM outbox WHERE published_at IS NULL ORDER BY id ASC LIMIT 100 OFFSET 50"
    );
    assert!(binds.is_empty());
}

#[test]
fn identifier_with_injection_characters_is_rejected() {
    for bad in [
        "users; DROP TABLE users",
        "name='x",
        "a b",
        "a.b",
        "",
        "1abc",
    ] {
        let error = Select::new(bad, COLS).build().unwrap_err();
        assert_eq!(error, QueryError::InvalidIdentifier(bad.to_string()));
    }
    let error = Select::new("users", COLS)
        .where_eq("name' OR '1'='1", "x")
        .build()
        .unwrap_err();
    assert!(matches!(error, QueryError::InvalidIdentifier(_)));
}

#[test]
fn empty_where_in_returns_error() {
    let error = Select::new("users", COLS)
        .where_in("id", Vec::<u64>::new())
        .build()
        .unwrap_err();
    assert_eq!(error, QueryError::EmptyWhereIn("id".to_string()));
}

#[test]
fn limit_without_offset_renders_only_limit() {
    let (sql, _) = Select::new("users", COLS).limit(5).build().unwrap();
    assert!(sql.ends_with(" LIMIT 5"));
    assert!(!sql.contains("OFFSET"));
}

// -- round-trip against in-memory SQLite (no MySQL, no service schema) --

#[tokio::test]
async fn generated_sql_runs_against_sqlite() {
    let pool = sqlx::sqlite::SqlitePoolOptions::new()
        .connect(":memory:")
        .await
        .unwrap();
    sqlx::query("CREATE TABLE users (id INTEGER PRIMARY KEY, username TEXT, email TEXT)")
        .execute(&pool)
        .await
        .unwrap();
    sqlx::query("INSERT INTO users (username, email) VALUES ('alice', 'a@x'), ('bob', 'b@x')")
        .execute(&pool)
        .await
        .unwrap();

    let (sql, binds) = Select::new("users", &["id", "username", "email"])
        .where_eq("username", "bob")
        .limit(1)
        .build()
        .unwrap();

    let mut query = sqlx::query_as::<_, (i64, String, String)>(&sql);
    for bind in binds {
        query = match bind {
            Bind::Text(value) => query.bind(value),
            Bind::Int(value) => query.bind(value),
            Bind::UInt(value) => query.bind(i64::try_from(value).unwrap()),
            Bind::Bool(value) => query.bind(value),
            Bind::Null => query.bind(Option::<String>::None),
        };
    }
    let (id, username, _) = query.fetch_one(&pool).await.unwrap();
    assert_eq!(id, 2);
    assert_eq!(username, "bob");
}

#[tokio::test]
async fn run_migrations_applies_migrator() {
    let pool = sqlx::sqlite::SqlitePoolOptions::new()
        .connect(":memory:")
        .await
        .unwrap();

    let dir = tempfile::tempdir().unwrap();
    std::fs::write(
        dir.path().join("0001_test.sql"),
        "CREATE TABLE marker (id INTEGER PRIMARY KEY);",
    )
    .unwrap();
    let migrator = sqlx::migrate::Migrator::new(dir.path()).await.unwrap();

    crate::run_migrations(&pool, &migrator).await.unwrap();
    let applied: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM _sqlx_migrations")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(applied, 1);
}
