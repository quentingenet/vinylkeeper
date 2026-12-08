#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The covers of the collection mosaics: only those of the Discogs image CDN, one per work. On
//! the PostgreSQL 17 of TEST_DATABASE_URL (tools/test_db.sh).

use std::time::Duration;

use sqlx::PgPool;
use time::OffsetDateTime;
use uuid::Uuid;
use vinylkeeper_application::collection_edits::{CollectionEditService, NewCollection};
use vinylkeeper_application::collections::CollectionRepository;
use vinylkeeper_application::signup::{NewMember, SignupRepository};
use vinylkeeper_infrastructure::collection_edits::PgCollectionEditRepository;
use vinylkeeper_infrastructure::collections::PgCollectionRepository;
use vinylkeeper_infrastructure::db::{DbSettings, pool};
use vinylkeeper_infrastructure::members::PgMemberRepository;

const OWNER: &str = "previews.owner";
/// Albums of this test only, far from the ids of the seeds and of the other tests
const FIRST_ALBUM: i32 = 900_101;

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
        "INSERT INTO external_sources (name) SELECT 'discogs' WHERE NOT EXISTS (SELECT 1 FROM external_sources WHERE name = 'discogs')",
    ] {
        sqlx::query(statement).execute(&pool).await.unwrap();
    }
    sqlx::query("DELETE FROM users WHERE username = $1")
        .bind(OWNER)
        .execute(&pool)
        .await
        .unwrap();
    sqlx::query("DELETE FROM albums WHERE id BETWEEN $1 AND $1 + 9")
        .bind(FIRST_ALBUM)
        .execute(&pool)
        .await
        .unwrap();
    pool
}

/// An album with that cover and master
async fn album(pool: &PgPool, offset: i32, image_url: Option<&str>, master: Option<&str>) -> i64 {
    let id = FIRST_ALBUM + offset;
    sqlx::query(
        "INSERT INTO albums (id, external_album_id, title, image_url, external_master_id, \
         external_source_id) SELECT $1, $2, 'Test album', $3, $4, id FROM external_sources \
         WHERE name = 'discogs'",
    )
    .bind(id)
    .bind(format!("99410{offset}"))
    .bind(image_url)
    .bind(master)
    .execute(pool)
    .await
    .unwrap();
    i64::from(id)
}

#[tokio::test]
async fn the_mosaic_draws_only_covers_the_proxy_serves() {
    let pool = database().await;
    let owner = PgMemberRepository::new(pool.clone())
        .create(
            NewMember {
                user_uuid: Uuid::new_v4(),
                username: OWNER,
                email: &format!("{OWNER}@example.org"),
                password_hash: "hash",
                timezone: "Europe/Paris",
                share_token: &format!("{OWNER}.token"),
            },
            OffsetDateTime::now_utc(),
        )
        .await
        .unwrap();
    let cover = |n: u8| format!("https://i.discogs.com/cover-{n}.jpeg");
    let albums = vec![
        album(&pool, 0, Some(&cover(0)), None).await,
        album(&pool, 1, Some(&cover(1)), Some("7001")).await,
        // Another pressing of the same work: one cover per work
        album(&pool, 2, Some(&cover(2)), Some("7001")).await,
        // The blank placeholder of Discogs, a non HTTPS cover, none at all
        album(
            &pool,
            3,
            Some("https://st.discogs.com/abc/images/spacer.gif"),
            None,
        )
        .await,
        album(&pool, 4, Some("http://i.discogs.com/cover-4.jpeg"), None).await,
        album(&pool, 5, Some(""), None).await,
        album(&pool, 6, None, None).await,
    ];
    let id = CollectionEditService::new(PgCollectionEditRepository::new(pool.clone()))
        .create(
            owner.id,
            &NewCollection {
                name: "Mosaic".to_owned(),
                description: None,
                is_public: false,
                mood_id: None,
                album_ids: albums,
                artist_ids: Vec::new(),
            },
        )
        .await
        .unwrap();

    let previews = PgCollectionRepository::new(pool.clone())
        .preview_images(&[id], 6)
        .await
        .unwrap();
    let mut covers = previews.get(&id).cloned().unwrap_or_default();
    covers.sort();
    assert_eq!(covers, [cover(0), cover(1)]);
}
