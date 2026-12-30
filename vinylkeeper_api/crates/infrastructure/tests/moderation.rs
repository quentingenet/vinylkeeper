#![allow(clippy::unwrap_used, clippy::expect_used)]
//! A decision on a moderation request: the rollback when
//! the spot is gone, updated_at kept when nothing changes. Against the PostgreSQL 17 of
//! TEST_DATABASE_URL (tools/test_db.sh).

use std::time::Duration;

use sqlx::PgPool;
use time::OffsetDateTime;
use uuid::Uuid;
use vinylkeeper_application::moderation::{DecisionOutcome, ModerationRepository};
use vinylkeeper_application::signup::{NewMember, SignupRepository};
use vinylkeeper_domain::moderation::Decision;
use vinylkeeper_infrastructure::db::{DbSettings, pool};
use vinylkeeper_infrastructure::members::PgMemberRepository;
use vinylkeeper_infrastructure::moderation::PgModerationRepository;

const USERNAME: &str = "moderation.member";
/// The tests of this file run at the same time: each has its own member
const RECIPIENT: &str = "moderation.recipient";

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
    for statement in [
        "INSERT INTO roles (name) VALUES ('user') ON CONFLICT (name) DO NOTHING",
        "INSERT INTO place_types (name) VALUES ('moderation.test') ON CONFLICT DO NOTHING",
    ] {
        sqlx::query(statement).execute(&pool).await.unwrap();
    }
    for status in ["pending", "approved", "rejected"] {
        sqlx::query(
            "INSERT INTO moderation_statuses (name) VALUES ($1) ON CONFLICT (name) DO NOTHING",
        )
        .bind(status)
        .execute(&pool)
        .await
        .unwrap();
    }
    pool
}

/// Its spots go first: places.submitted_by_id is SET NULL
async fn clean(pool: &PgPool) {
    clean_member(pool, USERNAME).await;
}

async fn clean_member(pool: &PgPool, username: &str) {
    sqlx::query(
        "DELETE FROM places WHERE submitted_by_id IN (SELECT id FROM users WHERE username = $1)",
    )
    .bind(username)
    .execute(pool)
    .await
    .unwrap();
    sqlx::query("DELETE FROM users WHERE username = $1")
        .bind(username)
        .execute(pool)
        .await
        .unwrap();
}

async fn status(pool: &PgPool, name: &str) -> i32 {
    sqlx::query_scalar("SELECT id FROM moderation_statuses WHERE name = $1")
        .bind(name)
        .fetch_one(pool)
        .await
        .unwrap()
}

/// A spot of the member, with a pending request: (place id, request id)
async fn spot(pool: &PgPool, member_id: i32, is_moderated: bool, is_valid: bool) -> (i32, i32) {
    let place_id: i32 = sqlx::query_scalar(
        "INSERT INTO places (name, address, city, country, place_type_id, submitted_by_id, \
            is_moderated, is_valid, updated_at) \
         SELECT 'Moderation spot', 'Somewhere', 'Paris', 'France', id, $1, $2, $3, \
            '2026-01-01 00:00:00+00' \
         FROM place_types WHERE name = 'moderation.test' RETURNING id",
    )
    .bind(member_id)
    .bind(is_moderated)
    .bind(is_valid)
    .fetch_one(pool)
    .await
    .unwrap();
    let request_id: i32 = sqlx::query_scalar(
        "INSERT INTO moderation_requests (place_id, user_id, status_id) \
         VALUES ($1, $2, $3) RETURNING id",
    )
    .bind(place_id)
    .bind(member_id)
    .bind(status(pool, "pending").await)
    .fetch_one(pool)
    .await
    .unwrap();
    (place_id, request_id)
}

async fn place(pool: &PgPool, id: i32) -> (bool, bool, OffsetDateTime) {
    sqlx::query_as("SELECT is_moderated, is_valid, updated_at FROM places WHERE id = $1")
        .bind(id)
        .fetch_one(pool)
        .await
        .unwrap()
}

async fn request_status(pool: &PgPool, id: i32) -> String {
    sqlx::query_scalar(
        "SELECT ms.name FROM moderation_requests mr \
         JOIN moderation_statuses ms ON ms.id = mr.status_id WHERE mr.id = $1",
    )
    .bind(id)
    .fetch_one(pool)
    .await
    .unwrap()
}

#[tokio::test]
async fn a_decision_changes_the_spot_only_when_it_must() {
    let pool = database().await;
    clean(&pool).await;
    let member = PgMemberRepository::new(pool.clone())
        .create(
            NewMember {
                user_uuid: Uuid::new_v4(),
                username: USERNAME,
                email: "moderation.member@example.org",
                password_hash: "hash",
                timezone: "Europe/Paris",
                share_token: "moderation.member.token",
            },
            OffsetDateTime::now_utc(),
        )
        .await
        .unwrap();
    let moderation = PgModerationRepository::new(pool.clone());
    let approved = status(&pool, "approved").await;
    let rejected = status(&pool, "rejected").await;
    let seeded = time::macros::datetime!(2026-01-01 00:00:00 UTC);

    // Pending spot approved: published, updated_at moves
    let (place_id, request_id) = spot(&pool, member.id, false, true).await;
    let outcome = moderation
        .decide(request_id, approved, place_id, Decision::Approve)
        .await
        .unwrap();
    assert_eq!(outcome, DecisionOutcome::Applied);
    let (is_moderated, is_valid, updated_at) = place(&pool, place_id).await;
    assert!(is_moderated && is_valid && updated_at > seeded);

    // Already published: nothing written on the spot, the request still changes status
    let (place_id, request_id) = spot(&pool, member.id, true, true).await;
    moderation
        .decide(request_id, approved, place_id, Decision::Approve)
        .await
        .unwrap();
    assert_eq!(place(&pool, place_id).await, (true, true, seeded));
    assert_eq!(request_status(&pool, request_id).await, "approved");

    // Rejected: unpublished and removed
    let (place_id, request_id) = spot(&pool, member.id, true, true).await;
    moderation
        .decide(request_id, rejected, place_id, Decision::Reject)
        .await
        .unwrap();
    let (is_moderated, is_valid, _) = place(&pool, place_id).await;
    assert!(!is_moderated && !is_valid);

    // Spot removed since: the request keeps its status
    let (place_id, request_id) = spot(&pool, member.id, true, false).await;
    let outcome = moderation
        .decide(request_id, approved, place_id, Decision::Approve)
        .await
        .unwrap();
    assert_eq!(outcome, DecisionOutcome::SpotGone);
    assert_eq!(request_status(&pool, request_id).await, "pending");
    clean(&pool).await;
}

#[tokio::test]
async fn only_the_spot_suggested_by_a_member_tells_them_of_its_approval() {
    let pool = database().await;
    clean_member(&pool, RECIPIENT).await;
    let member = PgMemberRepository::new(pool.clone())
        .create(
            NewMember {
                user_uuid: Uuid::new_v4(),
                username: RECIPIENT,
                email: "moderation.recipient@example.org",
                password_hash: "hash",
                timezone: "Europe/Paris",
                share_token: "moderation.recipient.token",
            },
            OffsetDateTime::now_utc(),
        )
        .await
        .unwrap();
    let moderation = PgModerationRepository::new(pool.clone());

    // The request that created the spot: its member is told
    let (place_id, created) = spot(&pool, member.id, false, true).await;
    assert_eq!(
        moderation
            .approval_recipient(created)
            .await
            .unwrap()
            .as_deref(),
        Some("moderation.recipient@example.org")
    );

    // An edit opens a request of its own: its approval tells nobody
    let edited: i32 = sqlx::query_scalar(
        "INSERT INTO moderation_requests (place_id, user_id, status_id) \
         VALUES ($1, $2, $3) RETURNING id",
    )
    .bind(place_id)
    .bind(member.id)
    .bind(status(&pool, "pending").await)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(moderation.approval_recipient(edited).await.unwrap(), None);

    // A spot suggested by an admin tells nobody either
    sqlx::query("INSERT INTO roles (name) VALUES ('admin') ON CONFLICT (name) DO NOTHING")
        .execute(&pool)
        .await
        .unwrap();
    sqlx::query(
        "UPDATE users SET is_superuser = true, \
            role_id = (SELECT id FROM roles WHERE name = 'admin') WHERE id = $1",
    )
    .bind(member.id)
    .execute(&pool)
    .await
    .unwrap();
    let (_, by_admin) = spot(&pool, member.id, false, true).await;
    assert_eq!(moderation.approval_recipient(by_admin).await.unwrap(), None);
    clean_member(&pool, RECIPIENT).await;
}
