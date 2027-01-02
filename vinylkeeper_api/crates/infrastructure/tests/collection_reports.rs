#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The reports on collections: who closed them, the
//! collection made private with its updated_at, the mail to the admin. CollectionReportService
//! runs on the PostgreSQL 17 of TEST_DATABASE_URL (tools/test_db.sh), with a mailer that only
//! records.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use sqlx::PgPool;
use time::OffsetDateTime;
use uuid::Uuid;
use vinylkeeper_application::collection_reports::{CollectionReportService, NewCollectionReport};
use vinylkeeper_application::error::AppError;
use vinylkeeper_application::mail::{Mail, Mailer};
use vinylkeeper_application::moderation::ModerationRepository;
use vinylkeeper_application::signup::{NewMember, SignupRepository};
use vinylkeeper_domain::reports::CollectionReason;
use vinylkeeper_domain::user::Member;
use vinylkeeper_infrastructure::collection_reports::PgCollectionReportRepository;
use vinylkeeper_infrastructure::db::{DbSettings, pool};
use vinylkeeper_infrastructure::members::PgMemberRepository;
use vinylkeeper_infrastructure::moderation::PgModerationRepository;

const OWNER: &str = "creports.owner";
const MEMBER: &str = "creports.member";
const ADMIN: &str = "creports.admin";

/// The collection, owner and reason of the mails, in order
#[derive(Clone, Default)]
struct Outbox(Arc<Mutex<Vec<String>>>);

impl Mailer for Outbox {
    async fn send(&self, to: &str, mail: Mail<'_>) -> bool {
        let Mail::CollectionReported {
            collection_name,
            owner_username,
            reason,
            ..
        } = mail
        else {
            panic!("unexpected mail {mail:?}");
        };
        self.0.lock().unwrap().push(format!(
            "{to}: {collection_name} of {owner_username} ({})",
            reason.label()
        ));
        true
    }
}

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
    sqlx::query("INSERT INTO roles (name) VALUES ('user') ON CONFLICT (name) DO NOTHING")
        .execute(&pool)
        .await
        .unwrap();
    pool
}

/// Collections and their reports go with the accounts (ON DELETE CASCADE). One account at a time,
/// the owner first: deleted in one statement, a report can lose its author or its admin (SET NULL)
/// after its collection is gone, which the foreign key refuses, depending on the order of the rows.
async fn clean(pool: &PgPool) {
    for username in [OWNER, MEMBER, ADMIN] {
        sqlx::query("DELETE FROM users WHERE username = $1")
            .bind(username)
            .execute(pool)
            .await
            .unwrap();
    }
}

async fn new_member(pool: &PgPool, username: &str) -> Member {
    PgMemberRepository::new(pool.clone())
        .create(
            NewMember {
                user_uuid: Uuid::new_v4(),
                username,
                email: &format!("{username}@example.org"),
                password_hash: "hash",
                timezone: "Europe/Paris",
                share_token: &format!("{username}.token"),
            },
            OffsetDateTime::now_utc(),
        )
        .await
        .unwrap()
}

async fn collection(pool: &PgPool, owner_id: i32, name: &str, is_public: bool) -> i32 {
    sqlx::query_scalar(
        "INSERT INTO collections (name, is_public, owner_id, created_at, updated_at) \
         VALUES ($1, $2, $3, '2026-01-01 00:00:00+00', '2026-01-01 00:00:00+00') RETURNING id",
    )
    .bind(name)
    .bind(is_public)
    .bind(owner_id)
    .fetch_one(pool)
    .await
    .unwrap()
}

async fn visibility(pool: &PgPool, id: i32) -> (bool, OffsetDateTime) {
    sqlx::query_as("SELECT is_public, updated_at FROM collections WHERE id = $1")
        .bind(id)
        .fetch_one(pool)
        .await
        .unwrap()
}

/// Status and closing admin of each report of the collection, oldest first
async fn reports(pool: &PgPool, collection_id: i32) -> Vec<(String, Option<i32>)> {
    sqlx::query_as(
        "SELECT status, resolved_by_id FROM collection_reports \
         WHERE collection_id = $1 ORDER BY id",
    )
    .bind(collection_id)
    .fetch_all(pool)
    .await
    .unwrap()
}

#[tokio::test]
async fn a_reported_collection_made_private_leaves_the_community() {
    let pool = database().await;
    clean(&pool).await;
    let owner = new_member(&pool, OWNER).await;
    let member = new_member(&pool, MEMBER).await;
    let admin = new_member(&pool, ADMIN).await;
    let outbox = Outbox::default();
    let service = CollectionReportService::new(
        PgCollectionReportRepository::new(pool.clone()),
        outbox.clone(),
        "admin@example.org".to_owned(),
    );
    let public = collection(&pool, owner.id, "Deals", true).await;
    let private = collection(&pool, owner.id, "Hidden", false).await;
    let seeded = time::macros::datetime!(2026-01-01 00:00:00 UTC);
    let spam = NewCollectionReport {
        reason: CollectionReason::Spam,
        comment: None,
    };

    // Reported by two members; never by its owner, never while private
    let notice = service.report(&member, public, &spam).await.unwrap();
    service.notify_admin(&notice).await;
    service.report(&admin, public, &spam).await.unwrap();
    let own = service.report(&owner, public, &spam).await;
    assert!(matches!(own, Err(AppError::InvalidInput(_))));
    let hidden = service.report(&member, private, &spam).await;
    assert!(matches!(hidden, Err(AppError::ResourceNotFound { .. })));

    let moderation = PgModerationRepository::new(pool.clone());
    let before = moderation.report_stats().await.unwrap().collections;

    // Made private from one report: both are resolved by the admin
    let page = service.reports().page(None, 1, 50).await.unwrap();
    let report_id = page
        .items
        .iter()
        .find(|report| report.collection.id == public)
        .unwrap()
        .id;
    let report = service.make_private(report_id, admin.id).await.unwrap();
    assert!(!report.collection.is_public);
    let (is_public, updated_at) = visibility(&pool, public).await;
    assert!(!is_public && updated_at > seeded);
    let resolved = ("resolved".to_owned(), Some(admin.id));
    assert_eq!(reports(&pool, public).await, [resolved.clone(), resolved]);
    // The admin panel counts them as closed
    let after = moderation.report_stats().await.unwrap().collections;
    assert_eq!(after.total, before.total);
    assert_eq!(after.open, before.open - 2);
    assert_eq!(after.resolved, before.resolved + 2);
    let again = service.make_private(report_id, admin.id).await;
    assert!(matches!(again, Err(AppError::InvalidState(_))));

    assert_eq!(
        *outbox.0.lock().unwrap(),
        ["admin@example.org: Deals of creports.owner (Spam or advertising)"]
    );
    clean(&pool).await;
}
