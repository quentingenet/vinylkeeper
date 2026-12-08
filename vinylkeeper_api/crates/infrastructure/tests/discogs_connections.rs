#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The tables of the Discogs connection on the PostgreSQL 17 of TEST_DATABASE_URL
//! (tools/test_db.sh): a request token serves once and expires, connecting again replaces the
//! connection, and a member's rows go with them.

use std::time::Duration;
use time::OffsetDateTime;

use sqlx::PgPool;
use uuid::Uuid;
use vinylkeeper_application::discogs_oauth::DiscogsConnectionRepository;
use vinylkeeper_application::signup::{NewMember, SignupRepository};
use vinylkeeper_domain::user::Member;
use vinylkeeper_infrastructure::db::{DbSettings, pool};
use vinylkeeper_infrastructure::discogs_oauth::PgDiscogsConnectionRepository;
use vinylkeeper_infrastructure::members::PgMemberRepository;

const MEMBER: &str = "discogs.connection.member";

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
    sqlx::query(
        "INSERT INTO roles (name) SELECT 'user' WHERE NOT EXISTS (SELECT 1 FROM roles WHERE name = 'user')",
    )
    .execute(&pool)
    .await
    .unwrap();
    sqlx::query("DELETE FROM users WHERE username = $1")
        .bind(MEMBER)
        .execute(&pool)
        .await
        .unwrap();
    pool
}

async fn new_member(pool: &PgPool) -> Member {
    PgMemberRepository::new(pool.clone())
        .create(
            NewMember {
                user_uuid: Uuid::new_v4(),
                username: MEMBER,
                email: &format!("{MEMBER}@example.org"),
                password_hash: "hash",
                timezone: "Europe/Paris",
                share_token: &format!("{MEMBER}.token"),
            },
            OffsetDateTime::now_utc(),
        )
        .await
        .unwrap()
}

#[tokio::test]
async fn requests_serve_once_and_connections_are_replaced() {
    let pool = database().await;
    let member = new_member(&pool).await;
    let repository = PgDiscogsConnectionRepository::new(pool.clone());
    let lifetime = time::Duration::minutes(15);
    let token = format!("rt-{}", Uuid::new_v4());

    repository
        .add_request(&token, "encrypted", member.id, lifetime)
        .await
        .unwrap();
    let pending = repository
        .take_request(&token, lifetime)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(
        (pending.user_id, pending.request_secret.as_str()),
        (member.id, "encrypted")
    );
    assert!(
        repository
            .take_request(&token, lifetime)
            .await
            .unwrap()
            .is_none()
    );

    // Past its lifetime a request is refused, and deleted all the same
    let old = format!("rt-{}", Uuid::new_v4());
    repository
        .add_request(&old, "encrypted", member.id, lifetime)
        .await
        .unwrap();
    sqlx::query(
        "UPDATE discogs_oauth_requests SET created_at = now() - interval '16 minutes' \
         WHERE request_token = $1",
    )
    .bind(&old)
    .execute(&pool)
    .await
    .unwrap();
    assert!(
        repository
            .take_request(&old, lifetime)
            .await
            .unwrap()
            .is_none()
    );
    let left: i64 =
        sqlx::query_scalar("SELECT count(*) FROM discogs_oauth_requests WHERE request_token = $1")
            .bind(&old)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(left, 0);

    assert!(repository.connection(member.id).await.unwrap().is_none());
    repository
        .save_connection(member.id, 1, "first", "t1", "s1")
        .await
        .unwrap();
    repository
        .save_connection(member.id, 2, "second", "t2", "s2")
        .await
        .unwrap();
    let connection = repository.connection(member.id).await.unwrap().unwrap();
    assert_eq!(
        (
            connection.discogs_username.as_str(),
            connection.access_token.as_str(),
            connection.access_secret.as_str()
        ),
        ("second", "t2", "s2")
    );
    assert_eq!(
        repository.username_of(member.id).await.unwrap().as_deref(),
        Some(MEMBER)
    );
    assert!(repository.delete_connection(member.id).await.unwrap());
    assert!(!repository.delete_connection(member.id).await.unwrap());

    sqlx::query("DELETE FROM users WHERE id = $1")
        .bind(member.id)
        .execute(&pool)
        .await
        .unwrap();
}
