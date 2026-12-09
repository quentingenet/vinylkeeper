#![allow(clippy::unwrap_used, clippy::expect_used)]
//! `vinylkeeper-api migrate` on databases of its own, made next to the test database of
//! TEST_DATABASE_URL (tools/test_db.sh): an empty one, one Alembic left at its last revision, as
//! production was, and one Alembic left behind.

use sqlx::postgres::PgPoolOptions;
use sqlx::{AssertSqlSafe, PgPool};
use vinylkeeper_api::migrate::{ALEMBIC_HEAD, BASELINE, MigrationError, Start, migrate};

/// A new empty database with that name, on the server of the test database
async fn fresh_database(name: &str) -> PgPool {
    let url = std::env::var("TEST_DATABASE_URL")
        .expect("TEST_DATABASE_URL must point to the test database, see tools/test_db.sh");
    let admin = PgPoolOptions::new()
        .max_connections(1)
        .connect(&url)
        .await
        .unwrap();
    // Names of this file only, written here
    for statement in [
        format!("DROP DATABASE IF EXISTS {name} WITH (FORCE)"),
        format!("CREATE DATABASE {name}"),
    ] {
        sqlx::query(AssertSqlSafe(statement))
            .execute(&admin)
            .await
            .unwrap();
    }
    admin.close().await;
    let (server, _) = url.rsplit_once('/').unwrap();
    PgPoolOptions::new()
        .max_connections(1)
        .connect(&format!("{server}/{name}"))
        .await
        .unwrap()
}

async fn table_exists(pool: &PgPool, table: &str) -> bool {
    sqlx::query_scalar("SELECT to_regclass($1) IS NOT NULL")
        .bind(table)
        .fetch_one(pool)
        .await
        .unwrap()
}

async fn count(pool: &PgPool, table: &str) -> i64 {
    sqlx::query_scalar(AssertSqlSafe(format!("SELECT count(*) FROM {table}")))
        .fetch_one(pool)
        .await
        .unwrap()
}

async fn alembic_at(pool: &PgPool, revision: &str) {
    sqlx::query("CREATE TABLE alembic_version (version_num varchar(32) PRIMARY KEY)")
        .execute(pool)
        .await
        .unwrap();
    sqlx::query("INSERT INTO alembic_version VALUES ($1)")
        .bind(revision)
        .execute(pool)
        .await
        .unwrap();
}

#[tokio::test]
async fn an_empty_database_gets_the_whole_schema_once() {
    let pool = fresh_database("vk_migrate_empty").await;
    assert_eq!(migrate(&pool).await.unwrap(), Start::Empty);
    assert!(table_exists(&pool, "public.users").await);
    let moods: i64 = sqlx::query_scalar("SELECT count(*) FROM moods")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(moods, 17);
    assert_eq!(count(&pool, "tag_mood_rules").await, 396);
    assert_eq!(migrate(&pool).await.unwrap(), Start::Tracked);
}

#[tokio::test]
async fn an_alembic_database_records_the_baseline_without_running_it() {
    let pool = fresh_database("vk_migrate_alembic").await;
    // As production was: the schema and the reference data of FastAPI, with a rule edited there
    sqlx::raw_sql(include_str!(
        "../../../migrations/20261208000000_baseline.sql"
    ))
    .execute(&pool)
    .await
    .unwrap();
    sqlx::raw_sql(include_str!(
        "../../../migrations/20261209000000_reference_data.sql"
    ))
    .execute(&pool)
    .await
    .unwrap();
    sqlx::query("UPDATE tag_mood_rules SET weight = 1 WHERE tag = 'Modal'")
        .execute(&pool)
        .await
        .unwrap();
    alembic_at(&pool, ALEMBIC_HEAD).await;
    assert_eq!(migrate(&pool).await.unwrap(), Start::FromAlembic);
    // The baseline is recorded, not run (its CREATE TABLE would fail here), and the reference
    // data only adds what is missing: nothing to add, and the edited rule is kept
    assert_eq!(count(&pool, "moods").await, 17);
    assert_eq!(count(&pool, "tag_mood_rules").await, 396);
    let modal: Vec<i16> =
        sqlx::query_scalar("SELECT weight FROM tag_mood_rules WHERE tag = 'Modal'")
            .fetch_all(&pool)
            .await
            .unwrap();
    assert!(modal.iter().all(|&weight| weight == 1));
    let versions: Vec<i64> = sqlx::query_scalar("SELECT version FROM _sqlx_migrations")
        .fetch_all(&pool)
        .await
        .unwrap();
    assert_eq!(versions.first(), Some(&BASELINE));
    assert_eq!(migrate(&pool).await.unwrap(), Start::Tracked);
}

#[tokio::test]
async fn an_alembic_database_behind_is_refused() {
    let pool = fresh_database("vk_migrate_behind").await;
    alembic_at(&pool, "c4e9a2f7b1d3").await;
    assert!(matches!(
        migrate(&pool).await,
        Err(MigrationError::AlembicBehind(revision)) if revision == "c4e9a2f7b1d3"
    ));
    assert!(!table_exists(&pool, "public._sqlx_migrations").await);
}
