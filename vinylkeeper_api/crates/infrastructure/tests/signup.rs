#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The SQL of the sign up, against the PostgreSQL 17 of TEST_DATABASE_URL (tools/test_db.sh).
//! Each test uses its own names and removes its accounts, so the tests may run together.

use std::time::Duration;
use time::OffsetDateTime;

use sqlx::PgPool;
use uuid::Uuid;
use vinylkeeper_application::signup::{EmailChange, NewMember, SignupRepository};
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
    // A database just migrated has no reference data
    sqlx::query("INSERT INTO roles (name) SELECT 'user' WHERE NOT EXISTS (SELECT 1 FROM roles WHERE name = 'user')")
        .execute(&pool)
        .await
        .unwrap();
    pool
}

async fn remove(pool: &PgPool, usernames: &[&str]) {
    sqlx::query("DELETE FROM users WHERE username = ANY($1)")
        .bind(usernames)
        .execute(pool)
        .await
        .unwrap();
}

/// The share token is unique in the table, so it is derived from the username
fn new_member<'a>(username: &'a str, email: &'a str, share_token: &'a str) -> NewMember<'a> {
    NewMember {
        user_uuid: Uuid::new_v4(),
        username,
        email,
        password_hash: "hash",
        timezone: "America/New_York",
        share_token,
    }
}

#[tokio::test]
async fn an_account_comes_with_its_first_collection_and_connection() {
    let pool = database().await;
    remove(&pool, &["signup.first"]).await;
    let members = PgMemberRepository::new(pool.clone());
    // PostgreSQL keeps microseconds
    let now = OffsetDateTime::now_utc();
    let now = now.replace_microsecond(now.microsecond()).unwrap();

    let member = members
        .create(
            new_member(
                "signup.first",
                "signup.first@example.org",
                "signup.first.token",
            ),
            now,
        )
        .await
        .unwrap();
    assert_eq!(member.username, "signup.first");
    assert_eq!(member.role, "user");
    assert_eq!(member.number_of_connections, 1);
    assert!(!member.is_admin() && !member.is_email_confirmed && member.is_accepted_terms);

    let (name, description, is_public, share_token): (String, String, bool, String) =
        sqlx::query_as(
            "SELECT name, description, is_public, share_token FROM collections WHERE owner_id = $1",
        )
        .bind(member.id)
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(name, "signup.first's collection");
    assert_eq!(description, "My first collection");
    assert!(!is_public);
    assert_eq!(share_token, "signup.first.token");

    let (last_login, last_seen_at, timezone): (OffsetDateTime, OffsetDateTime, String) =
        sqlx::query_as("SELECT last_login, last_seen_at, timezone FROM users WHERE id = $1")
            .bind(member.id)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!((last_login, last_seen_at), (now, now));
    assert_eq!(timezone, "America/New_York");

    assert!(
        members
            .is_email_taken("SIGNUP.First@example.org")
            .await
            .unwrap()
    );
    assert!(members.is_username_taken("signup.first").await.unwrap());
    assert!(!members.is_username_taken("Signup.First").await.unwrap());
    remove(&pool, &["signup.first"]).await;
}

#[tokio::test]
async fn emails_are_confirmed_or_changed_only_from_the_expected_address() {
    let pool = database().await;
    remove(&pool, &["signup.change", "signup.taken"]).await;
    let members = PgMemberRepository::new(pool.clone());
    let now = OffsetDateTime::now_utc();
    let member = members
        .create(
            new_member(
                "signup.change",
                "signup.change@example.org",
                "signup.change.token",
            ),
            now,
        )
        .await
        .unwrap();
    members
        .create(
            new_member(
                "signup.taken",
                "signup.taken@example.org",
                "signup.taken.token",
            ),
            now,
        )
        .await
        .unwrap();

    assert!(
        !members
            .confirm_email(member.id, "other@example.org")
            .await
            .unwrap()
    );
    assert!(
        members
            .confirm_email(member.id, "signup.change@example.org")
            .await
            .unwrap()
    );

    let stale = members
        .change_email(member.id, "other@example.org", "signup.new@example.org")
        .await;
    assert_eq!(stale.unwrap(), EmailChange::Stale);
    // The unique index on lower(email) refuses an address taken whatever its case
    let taken = members
        .change_email(
            member.id,
            "signup.change@example.org",
            "SIGNUP.TAKEN@example.org",
        )
        .await;
    assert_eq!(taken.unwrap(), EmailChange::Taken);
    let changed = members
        .change_email(
            member.id,
            "signup.change@example.org",
            "signup.new@example.org",
        )
        .await;
    assert_eq!(changed.unwrap(), EmailChange::Changed);
    remove(&pool, &["signup.change", "signup.taken"]).await;
}
