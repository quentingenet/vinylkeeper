#![allow(clippy::unwrap_used, clippy::expect_used)]
//! An add to the wishlist: the artist is recorded under the
//! name cleaned of its Discogs marks, like the wish, an album already known is left as it is, and
//! a second add creates nothing. WishlistService runs on the PostgreSQL 17 of TEST_DATABASE_URL
//! (tools/test_db.sh).

use std::time::Duration;
use time::OffsetDateTime;

use sqlx::PgPool;
use uuid::Uuid;
use vinylkeeper_application::signup::{NewMember, SignupRepository};
use vinylkeeper_application::wishlist::WishlistService;
use vinylkeeper_domain::discogs::{DiscogsReference, EntityKind};
use vinylkeeper_domain::user::Member;
use vinylkeeper_infrastructure::db::{DbSettings, pool};
use vinylkeeper_infrastructure::members::PgMemberRepository;
use vinylkeeper_infrastructure::wishlist::PgWishlistRepository;

const MEMBER: &str = "wishlist.member";
/// Discogs ids of this test only, far from those of the seeds
const ARTIST_ID: &str = "990000000001";
const ALBUM_ID: &str = "990000000002";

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
    for statement in [
        "INSERT INTO roles (name) SELECT 'user' WHERE NOT EXISTS (SELECT 1 FROM roles WHERE name = 'user')",
        // Found by name: reference ids depend on the order each database received them
        "INSERT INTO external_sources (name) SELECT 'discogs' WHERE NOT EXISTS (SELECT 1 FROM external_sources WHERE name = 'discogs')",
        "INSERT INTO entity_types (name) SELECT n FROM (VALUES ('album'), ('artist')) AS t(n) WHERE NOT EXISTS (SELECT 1 FROM entity_types WHERE name = t.n)",
    ] {
        sqlx::query(statement).execute(&pool).await.unwrap();
    }
    pool
}

async fn clean(pool: &PgPool) {
    sqlx::query("DELETE FROM users WHERE username = $1")
        .bind(MEMBER)
        .execute(pool)
        .await
        .unwrap();
    sqlx::query("DELETE FROM artists WHERE external_artist_id = $1")
        .bind(ARTIST_ID)
        .execute(pool)
        .await
        .unwrap();
    sqlx::query("DELETE FROM albums WHERE external_album_id = $1")
        .bind(ALBUM_ID)
        .execute(pool)
        .await
        .unwrap();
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

fn reference(external_id: &str, kind: EntityKind, title: &str) -> DiscogsReference {
    DiscogsReference {
        external_id: external_id.to_owned(),
        kind,
        title: title.to_owned(),
        image_url: String::new(),
    }
}

async fn title(pool: &PgPool, sql: &'static str, external_id: &str) -> Option<String> {
    sqlx::query_scalar(sql)
        .bind(external_id)
        .fetch_one(pool)
        .await
        .unwrap()
}

#[tokio::test]
async fn an_add_records_and_wishes_the_cleaned_name() {
    let pool = database().await;
    clean(&pool).await;
    let member = new_member(&pool).await;
    let service = WishlistService::new(PgWishlistRepository::new(pool.clone()));

    let added = service
        .add(
            member.id,
            &reference(ARTIST_ID, EntityKind::Artist, "Wings (2)"),
        )
        .await
        .unwrap();
    assert!(added.is_new);
    assert_eq!(added.wish.title, "Wings");
    let artist = "SELECT title FROM artists WHERE external_artist_id = $1";
    assert_eq!(
        title(&pool, artist, ARTIST_ID).await.as_deref(),
        Some("Wings")
    );

    // A second add finds the wish, whatever the title sent
    let again = service
        .add(member.id, &reference(ARTIST_ID, EntityKind::Artist, "Paul"))
        .await
        .unwrap();
    assert!(!again.is_new);
    assert_eq!(again.wish.id, added.wish.id);

    // An album already known keeps its title; the wish takes the one sent
    sqlx::query(
        "INSERT INTO albums (external_album_id, title, external_source_id) \
         SELECT $1, 'Known', id FROM external_sources WHERE name = 'discogs'",
    )
    .bind(ALBUM_ID)
    .execute(&pool)
    .await
    .unwrap();
    let album_wish = service
        .add(
            member.id,
            &reference(ALBUM_ID, EntityKind::Album, "Sent title"),
        )
        .await
        .unwrap();
    assert_eq!(album_wish.wish.title, "Sent title");
    let album = "SELECT title FROM albums WHERE external_album_id = $1";
    assert_eq!(
        title(&pool, album, ALBUM_ID).await.as_deref(),
        Some("Known")
    );

    let wishes: i64 = sqlx::query_scalar("SELECT count(*) FROM wishlist WHERE user_id = $1")
        .bind(member.id)
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(wishes, 2);

    service.remove(member.id, added.wish.id).await.unwrap();
    assert!(service.remove(member.id, added.wish.id).await.is_err());
    clean(&pool).await;
}
