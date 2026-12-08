#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The SQL of a new password and of an account deleted by its member, against the PostgreSQL 17
//! of TEST_DATABASE_URL (tools/test_db.sh). Each test uses its own names and removes its accounts.

use std::time::Duration;
use time::OffsetDateTime;

use sqlx::PgPool;
use uuid::Uuid;
use vinylkeeper_application::credentials::CredentialRepository;
use vinylkeeper_application::signup::{NewMember, SignupRepository};
use vinylkeeper_infrastructure::db::{DbSettings, pool};
use vinylkeeper_infrastructure::members::PgMemberRepository;

async fn database() -> PgPool {
    let url = std::env::var("TEST_DATABASE_URL")
        .expect("TEST_DATABASE_URL must point to the test database, see tools/test_db.sh");
    let pool = pool(&DbSettings {
        url,
        max_connections: 4,
        acquire_timeout: Duration::from_secs(7),
        max_lifetime: Duration::from_secs(600),
        statement_timeout_ms: 4000,
        lock_timeout_ms: 1000,
    })
    .unwrap();
    sqlx::query("INSERT INTO roles (name) SELECT 'user' WHERE NOT EXISTS (SELECT 1 FROM roles WHERE name = 'user')")
        .execute(&pool)
        .await
        .unwrap();
    pool
}

async fn remove(pool: &PgPool, username: &str) {
    sqlx::query("DELETE FROM users WHERE username = $1")
        .bind(username)
        .execute(pool)
        .await
        .unwrap();
}

async fn create(members: &PgMemberRepository, username: &str) -> i32 {
    let email = format!("{username}@example.org");
    let share_token = format!("{username}.token");
    let member = NewMember {
        user_uuid: Uuid::new_v4(),
        username,
        email: &email,
        password_hash: "first-hash",
        timezone: "Europe/Paris",
        share_token: &share_token,
    };
    members
        .create(member, OffsetDateTime::now_utc())
        .await
        .unwrap()
        .id
}

#[tokio::test]
async fn a_new_password_comes_with_a_new_token_version() {
    let pool = database().await;
    remove(&pool, "credentials.password").await;
    let members = PgMemberRepository::new(pool.clone());
    let id = create(&members, "credentials.password").await;

    assert_eq!(
        members.password_hash(id).await.unwrap().as_deref(),
        Some("first-hash")
    );
    assert!(members.update_password(id, "second-hash", 1).await.unwrap());
    assert_eq!(
        members.password_hash(id).await.unwrap().as_deref(),
        Some("second-hash")
    );
    let (version,): (i32,) = sqlx::query_as("SELECT token_version FROM users WHERE id = $1")
        .bind(id)
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(version, 1);
    remove(&pool, "credentials.password").await;
}

#[tokio::test]
async fn a_deleted_account_takes_its_collections_along() {
    let pool = database().await;
    remove(&pool, "credentials.delete").await;
    let members = PgMemberRepository::new(pool.clone());
    let id = create(&members, "credentials.delete").await;

    assert!(members.delete(id).await.unwrap());
    let (collections,): (i64,) =
        sqlx::query_as("SELECT count(*) FROM collections WHERE owner_id = $1")
            .bind(id)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(collections, 0);

    // Gone already: nothing to delete, nothing to update, no hash
    assert!(!members.delete(id).await.unwrap());
    assert!(!members.update_password(id, "hash", 1).await.unwrap());
    assert_eq!(members.password_hash(id).await.unwrap(), None);
}
