//! Shared db-core helpers against real MySQL rows.

#[macro_use]
mod common;

use common::test_state;
use sqlx::MySqlPool;
use user_service::routes::build_router;

/// The shared `db-core` helpers return *any* `FromRow` struct; exercise
/// `find_by_id` against a real MySQL row.
#[sqlx::test(migrator = "user_service::db::MIGRATOR")]
async fn find_by_id_returns_user_row(pool: MySqlPool) {
    let api = build_router(test_state(pool.clone()));
    register!(&api, "oscar", "oscar@example.com", "pw");

    let id: u64 = sqlx::query_scalar("SELECT id FROM users WHERE username = 'oscar'")
        .fetch_one(&pool)
        .await
        .expect("registered user should exist");

    let user: user_service::db::UserRow = db_core::find_by_id(
        &pool,
        "users",
        &[
            "id",
            "guid",
            "username",
            "email",
            "password_hash",
            "avatar",
            "last_logged_in",
        ],
        id,
    )
    .await
    .expect("query should succeed")
    .expect("user row should exist");

    assert_eq!(user.id, id);
    assert_eq!(user.username, "oscar");
}
