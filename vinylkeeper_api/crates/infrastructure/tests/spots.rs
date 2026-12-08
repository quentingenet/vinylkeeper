#![allow(clippy::unwrap_used, clippy::expect_used)]
//! A suggested or edited spot: its moderation requests,
//! updated_at, the mail to the admin. SpotService runs on the PostgreSQL 17 of
//! TEST_DATABASE_URL (tools/test_db.sh), with a geocoder and a mailer that only record.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use sqlx::PgPool;
use time::OffsetDateTime;
use uuid::Uuid;
use vinylkeeper_application::mail::{Mail, Mailer};
use vinylkeeper_application::signup::{NewMember, SignupRepository};
use vinylkeeper_application::spots::{Geocoder, NewSpot, SpotChanges, SpotService};
use vinylkeeper_domain::user::Member;
use vinylkeeper_infrastructure::atlas::PgAtlasRepository;
use vinylkeeper_infrastructure::db::{DbSettings, pool};
use vinylkeeper_infrastructure::members::PgMemberRepository;

const USERNAME: &str = "spots.member";
const PLACE_TYPE: &str = "spots.test";

/// Paris for any city
struct FixedGeocoder;

impl Geocoder for FixedGeocoder {
    async fn locate(&self, _city: &str, _country: &str) -> Option<(f64, f64)> {
        Some((48.85, 2.35))
    }
}

/// The recipients and spot names of the mails, in order
#[derive(Clone, Default)]
struct Outbox(Arc<Mutex<Vec<String>>>);

impl Mailer for Outbox {
    async fn send(&self, to: &str, mail: Mail<'_>) -> bool {
        let Mail::NewAtlasSpot { place_name, .. } = mail else {
            panic!("unexpected mail {mail:?}");
        };
        self.0.lock().unwrap().push(format!("{to}: {place_name}"));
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
        "INSERT INTO moderation_statuses (name) SELECT 'pending' WHERE NOT EXISTS (SELECT 1 FROM moderation_statuses WHERE name = 'pending')",
        "INSERT INTO place_types (name) VALUES ('spots.test') ON CONFLICT DO NOTHING",
    ] {
        sqlx::query(statement).execute(&pool).await.unwrap();
    }
    pool
}

/// Its spots go with it: places.submitted_by_id is SET NULL, so they are removed first
async fn clean(pool: &PgPool) {
    sqlx::query(
        "DELETE FROM places WHERE submitted_by_id IN (SELECT id FROM users WHERE username = $1)",
    )
    .bind(USERNAME)
    .execute(pool)
    .await
    .unwrap();
    sqlx::query("DELETE FROM users WHERE username = $1")
        .bind(USERNAME)
        .execute(pool)
        .await
        .unwrap();
}

async fn member(pool: &PgPool) -> Member {
    PgMemberRepository::new(pool.clone())
        .create(
            NewMember {
                user_uuid: Uuid::new_v4(),
                username: USERNAME,
                email: "spots.member@example.org",
                password_hash: "hash",
                timezone: "Europe/Paris",
                share_token: "spots.member.token",
            },
            OffsetDateTime::now_utc(),
        )
        .await
        .unwrap()
}

async fn place_type_id(pool: &PgPool) -> i64 {
    let id: i32 = sqlx::query_scalar("SELECT id FROM place_types WHERE name = $1")
        .bind(PLACE_TYPE)
        .fetch_one(pool)
        .await
        .unwrap();
    i64::from(id)
}

/// Requests of the spot, and whether it is published, and its updated_at
async fn state(pool: &PgPool, place_id: i32) -> (i64, bool, OffsetDateTime) {
    let requests: i64 =
        sqlx::query_scalar("SELECT count(*) FROM moderation_requests WHERE place_id = $1")
            .bind(place_id)
            .fetch_one(pool)
            .await
            .unwrap();
    let (is_moderated, updated_at): (bool, OffsetDateTime) =
        sqlx::query_as("SELECT is_moderated, updated_at FROM places WHERE id = $1")
            .bind(place_id)
            .fetch_one(pool)
            .await
            .unwrap();
    (requests, is_moderated, updated_at)
}

async fn publish(pool: &PgPool, place_id: i32) {
    sqlx::query("UPDATE places SET is_moderated = true WHERE id = $1")
        .bind(place_id)
        .execute(pool)
        .await
        .unwrap();
}

#[tokio::test]
async fn a_spot_waits_for_an_admin_when_suggested_and_when_its_published_content_changes() {
    let pool = database().await;
    clean(&pool).await;
    let member = member(&pool).await;
    let outbox = Outbox::default();
    let spots = SpotService::new(
        PgAtlasRepository::new(pool.clone()),
        FixedGeocoder,
        outbox.clone(),
        "admin@example.org".to_owned(),
    );

    let spot = NewSpot {
        name: "Spots Shop".to_owned(),
        address: "1 rue Neuve".to_owned(),
        city: "Paris".to_owned(),
        country: "France".to_owned(),
        latitude: None,
        longitude: None,
        description: None,
        source_url: None,
        place_type_id: place_type_id(&pool).await,
    };
    let (created, suggestion) = spots.create(&member, &spot).await.unwrap();
    let id = created.place.id;
    assert_eq!(
        (created.place.latitude, created.place.longitude),
        (Some(48.85), Some(2.35))
    );
    let (requests, is_moderated, created_at) = state(&pool, id).await;
    assert_eq!((requests, is_moderated), (1, false));
    spots.notify_admin(&suggestion).await;

    // Still pending: an edit opens no second request
    let description = SpotChanges {
        description: Some(Some("Jazz".to_owned())),
        ..SpotChanges::default()
    };
    let (_, suggestion) = spots
        .update(&member, id, description.clone())
        .await
        .unwrap();
    assert!(suggestion.is_none());
    let (requests, _, edited_at) = state(&pool, id).await;
    assert_eq!(requests, 1);
    assert!(edited_at > created_at);

    // Published, and sent the same values: nothing is written, updated_at stays
    publish(&pool, id).await;
    let (_, suggestion) = spots.update(&member, id, description).await.unwrap();
    assert!(suggestion.is_none());
    assert_eq!(state(&pool, id).await, (1, true, edited_at));

    // Published, and changed: back to moderation with a new request
    let name = SpotChanges {
        name: Some(Some("Spots Shop & Bar".to_owned())),
        ..SpotChanges::default()
    };
    let (_, suggestion) = spots.update(&member, id, name).await.unwrap();
    let suggestion = suggestion.expect("the admin is told");
    let (requests, is_moderated, _) = state(&pool, id).await;
    assert_eq!((requests, is_moderated), (2, false));
    spots.notify_admin(&suggestion).await;

    assert_eq!(
        *outbox.0.lock().unwrap(),
        [
            "admin@example.org: Spots Shop",
            "admin@example.org: Spots Shop & Bar"
        ]
    );
    clean(&pool).await;
}
