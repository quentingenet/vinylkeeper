#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Runs against the PostgreSQL 17 given by TEST_DATABASE_URL, migrated by tools/test_db.sh
//! (tools/test_db.sh starts one with podman on port 55432).

use std::time::Duration;

use vinylkeeper_infrastructure::db::{DbSettings, pool};

fn settings(statement_timeout_ms: u64) -> DbSettings {
    let url = std::env::var("TEST_DATABASE_URL")
        .expect("TEST_DATABASE_URL must point to the test database, see tools/test_db.sh");
    DbSettings {
        url,
        max_connections: 12,
        acquire_timeout: Duration::from_secs(7),
        max_lifetime: Duration::from_secs(600),
        statement_timeout_ms,
        lock_timeout_ms: 1000,
    }
}

/// sqlx only takes SQL written in the code, so each SHOW is spelled out
async fn show(pool: &sqlx::PgPool, sql: &'static str) -> String {
    sqlx::query_scalar(sql).fetch_one(pool).await.unwrap()
}

#[tokio::test]
async fn sessions_get_the_settings_of_the_python_backend() {
    let pool = pool(&settings(4000)).unwrap();
    assert_eq!(show(&pool, "SHOW timezone").await, "Europe/Paris");
    assert_eq!(show(&pool, "SHOW statement_timeout").await, "4s");
    assert_eq!(show(&pool, "SHOW lock_timeout").await, "1s");
    assert_eq!(
        show(&pool, "SHOW application_name").await,
        "vinylkeeper_api"
    );
}

#[tokio::test]
async fn a_slow_query_is_cancelled_by_the_statement_timeout() {
    let pool = pool(&settings(100)).unwrap();
    let error = sqlx::query("SELECT pg_sleep(1)")
        .execute(&pool)
        .await
        .unwrap_err();
    // 57014 is query_canceled. The API will answer it with the generic 500, as FastAPI does.
    let code = error.as_database_error().and_then(|e| e.code());
    assert_eq!(code.as_deref(), Some("57014"));
}

#[tokio::test]
async fn the_schema_is_migrated() {
    let pool = pool(&settings(4000)).unwrap();
    let applied: i64 = sqlx::query_scalar("SELECT count(*) FROM _sqlx_migrations WHERE success")
        .fetch_one(&pool)
        .await
        .expect("run tools/test_db.sh first");
    assert!(applied > 0, "run tools/test_db.sh first");
}

#[test]
fn a_malformed_url_is_refused() {
    let mut settings = settings(5000);
    settings.url = "not a url".to_owned();
    assert!(pool(&settings).is_err());
}

#[tokio::test]
async fn days_are_counted_in_paris_time() {
    // 23:30 UTC on 30 June is already 1 July in Paris
    let pool = pool(&settings(4000)).unwrap();
    let day: String =
        sqlx::query_scalar("SELECT (timestamptz '2026-06-30 23:30:00+00')::date::text")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(day, "2026-07-01");
}
