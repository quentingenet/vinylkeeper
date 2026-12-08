#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The reports on Atlas spots: who closed them, updated_at
//! kept when an admin correction changes nothing, the mail to the admin. PlaceReportService runs
//! on the PostgreSQL 17 of TEST_DATABASE_URL (tools/test_db.sh), with a geocoder and a mailer
//! that only record.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use sqlx::PgPool;
use time::OffsetDateTime;
use uuid::Uuid;
use vinylkeeper_application::error::AppError;
use vinylkeeper_application::mail::{Mail, Mailer};
use vinylkeeper_application::place_reports::{NewPlaceReport, PlaceReportService};
use vinylkeeper_application::signup::{NewMember, SignupRepository};
use vinylkeeper_application::spots::{Geocoder, SpotChanges};
use vinylkeeper_domain::reports::PlaceIssue;
use vinylkeeper_domain::user::Member;
use vinylkeeper_infrastructure::atlas::PgAtlasRepository;
use vinylkeeper_infrastructure::db::{DbSettings, pool};
use vinylkeeper_infrastructure::members::PgMemberRepository;
use vinylkeeper_infrastructure::place_reports::PgPlaceReportRepository;

const MEMBER: &str = "reports.member";
const ADMIN: &str = "reports.admin";

/// Lyon for any city
struct FixedGeocoder;

impl Geocoder for FixedGeocoder {
    async fn locate(&self, _city: &str, _country: &str) -> Option<(f64, f64)> {
        Some((45.76, 4.83))
    }
}

/// The spot names and issue labels of the mails, in order
#[derive(Clone, Default)]
struct Outbox(Arc<Mutex<Vec<String>>>);

impl Mailer for Outbox {
    async fn send(&self, to: &str, mail: Mail<'_>) -> bool {
        let Mail::AtlasSpotReported {
            place_name,
            issues,
            comment,
            ..
        } = mail
        else {
            panic!("unexpected mail {mail:?}");
        };
        let labels: Vec<&str> = issues.iter().map(|issue| issue.label()).collect();
        self.0.lock().unwrap().push(format!(
            "{to}: {place_name} [{}] {comment:?}",
            labels.join(", ")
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
    for statement in [
        "INSERT INTO roles (name) SELECT 'user' WHERE NOT EXISTS (SELECT 1 FROM roles WHERE name = 'user')",
        "INSERT INTO place_types (name) VALUES ('reports.test') ON CONFLICT DO NOTHING",
    ] {
        sqlx::query(statement).execute(&pool).await.unwrap();
    }
    pool
}

/// The spots go first, their reports with them: places.submitted_by_id is SET NULL
async fn clean(pool: &PgPool) {
    sqlx::query(
        "DELETE FROM places WHERE submitted_by_id IN \
            (SELECT id FROM users WHERE username = ANY($1))",
    )
    .bind([MEMBER, ADMIN])
    .execute(pool)
    .await
    .unwrap();
    sqlx::query("DELETE FROM users WHERE username = ANY($1)")
        .bind([MEMBER, ADMIN])
        .execute(pool)
        .await
        .unwrap();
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

/// A published spot of the member
async fn spot(pool: &PgPool, member_id: i32, name: &str) -> i32 {
    sqlx::query_scalar(
        "INSERT INTO places (name, address, city, country, latitude, longitude, place_type_id, \
            submitted_by_id, is_moderated, is_valid, updated_at) \
         SELECT $1, '1 rue Neuve', 'Paris', 'France', 48.85, 2.35, id, $2, true, true, \
            '2026-01-01 00:00:00+00' \
         FROM place_types WHERE name = 'reports.test' RETURNING id",
    )
    .bind(name)
    .bind(member_id)
    .fetch_one(pool)
    .await
    .unwrap()
}

async fn place(pool: &PgPool, id: i32) -> (String, f64, bool, OffsetDateTime) {
    sqlx::query_as("SELECT city, latitude, is_valid, updated_at FROM places WHERE id = $1")
        .bind(id)
        .fetch_one(pool)
        .await
        .unwrap()
}

/// Status and closing admin of each report of the spot, oldest first
async fn reports(pool: &PgPool, place_id: i32) -> Vec<(String, Option<i32>)> {
    sqlx::query_as(
        "SELECT status, resolved_by_id FROM place_reports WHERE place_id = $1 ORDER BY id",
    )
    .bind(place_id)
    .fetch_all(pool)
    .await
    .unwrap()
}

#[tokio::test]
async fn reports_are_closed_by_the_admin_who_fixes_the_spot() {
    let pool = database().await;
    clean(&pool).await;
    let member = new_member(&pool, MEMBER).await;
    let admin = new_member(&pool, ADMIN).await;
    let outbox = Outbox::default();
    let service = PlaceReportService::new(
        PgPlaceReportRepository::new(pool.clone()),
        PgAtlasRepository::new(pool.clone()),
        FixedGeocoder,
        outbox.clone(),
        "admin@example.org".to_owned(),
    );
    let fixed = spot(&pool, member.id, "Reports Shop").await;
    let closed = spot(&pool, member.id, "Reports Bar").await;
    let seeded = time::macros::datetime!(2026-01-01 00:00:00 UTC);

    // Reported by both, the member twice in a row
    let report = NewPlaceReport {
        issues: vec![PlaceIssue::Address, PlaceIssue::Closed],
        comment: Some("Moved to Lyon".to_owned()),
    };
    let notice = service.report(&member, fixed, &report).await.unwrap();
    service.notify_admin(&notice).await;
    let again = service.report(&member, fixed, &report).await;
    assert!(matches!(again, Err(AppError::AlreadyReported(_))));
    service.report(&admin, fixed, &report).await.unwrap();
    service.report(&member, closed, &report).await.unwrap();

    // Sent the stored name: nothing is written
    let same = SpotChanges {
        name: Some(Some("Reports Shop".to_owned())),
        ..SpotChanges::default()
    };
    service.correct(fixed, same).await.unwrap();
    assert_eq!(
        place(&pool, fixed).await,
        ("Paris".to_owned(), 48.85, true, seeded)
    );

    // A new city without coordinates moves the pin there
    let moved = SpotChanges {
        city: Some(Some("Lyon".to_owned())),
        ..SpotChanges::default()
    };
    let (_, fields) = service.correct(fixed, moved).await.unwrap();
    assert_eq!(fields, ["city", "latitude", "longitude"]);
    let (city, latitude, _, updated_at) = place(&pool, fixed).await;
    assert_eq!((city.as_str(), latitude), ("Lyon", 45.76));
    assert!(updated_at > seeded);

    // Resolving one report resolves every open report of the spot, and no other
    let first = service.reports().page(None, 1, 50).await.unwrap();
    let report_id = first
        .items
        .iter()
        .find(|report| report.place.id == fixed)
        .unwrap()
        .id;
    service
        .reports()
        .resolve(report_id, admin.id)
        .await
        .unwrap();
    let resolved = ("resolved".to_owned(), Some(admin.id));
    assert_eq!(
        reports(&pool, fixed).await,
        [resolved.clone(), resolved.clone()]
    );
    assert_eq!(reports(&pool, closed).await, [("open".to_owned(), None)]);

    // Removed: off the map, its open report resolved
    service.remove(closed, admin.id).await.unwrap();
    let (_, _, is_valid, _) = place(&pool, closed).await;
    assert!(!is_valid);
    assert_eq!(reports(&pool, closed).await, [resolved]);
    let gone = service.remove(closed, admin.id).await;
    assert!(matches!(gone, Err(AppError::ResourceNotFound { .. })));

    assert_eq!(
        *outbox.0.lock().unwrap(),
        [
            "admin@example.org: Reports Shop [Address is wrong, or the spot has moved, \
             Permanently closed] Some(\"Moved to Lyon\")"
        ]
    );
    clean(&pool).await;
}
