#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The SQL of the likes of the Atlas, against the PostgreSQL 17 of TEST_DATABASE_URL
//! (tools/test_db.sh). The test makes its own member and spots and removes them.

use std::time::Duration;
use time::OffsetDateTime;

use sqlx::PgPool;
use uuid::Uuid;
use vinylkeeper_application::atlas::AtlasRepository;
use vinylkeeper_application::signup::{NewMember, SignupRepository};
use vinylkeeper_infrastructure::atlas::PgAtlasRepository;
use vinylkeeper_infrastructure::db::{DbSettings, pool};
use vinylkeeper_infrastructure::members::PgMemberRepository;

const USERNAME: &str = "likes.member";
const PLACE_NAME: &str = "likes.test spot";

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
    sqlx::query("INSERT INTO place_types (name) VALUES ('likes.test') ON CONFLICT DO NOTHING")
        .execute(&pool)
        .await
        .unwrap();
    pool
}

async fn clean(pool: &PgPool) {
    sqlx::query("DELETE FROM places WHERE name = $1")
        .bind(PLACE_NAME)
        .execute(pool)
        .await
        .unwrap();
    sqlx::query("DELETE FROM users WHERE username = $1")
        .bind(USERNAME)
        .execute(pool)
        .await
        .unwrap();
}

async fn spot(pool: &PgPool, is_moderated: bool) -> i32 {
    sqlx::query_scalar(
        "INSERT INTO places (name, address, city, country, place_type_id, is_moderated, is_valid) \
         SELECT $1, 'Somewhere', 'Paris', 'France', id, $2, true \
         FROM place_types WHERE name = 'likes.test' RETURNING id",
    )
    .bind(PLACE_NAME)
    .bind(is_moderated)
    .fetch_one(pool)
    .await
    .unwrap()
}

#[tokio::test]
async fn a_like_is_added_once_and_removed_once() {
    let pool = database().await;
    clean(&pool).await;
    let member = PgMemberRepository::new(pool.clone())
        .create(
            NewMember {
                user_uuid: Uuid::new_v4(),
                username: USERNAME,
                email: "likes.member@example.org",
                password_hash: "hash",
                timezone: "Europe/Paris",
                share_token: "likes.member.token",
            },
            OffsetDateTime::now_utc(),
        )
        .await
        .unwrap();
    let atlas = PgAtlasRepository::new(pool.clone());
    let moderated = spot(&pool, true).await;
    let pending = spot(&pool, false).await;

    assert_eq!(
        atlas
            .moderated_place_name(moderated)
            .await
            .unwrap()
            .as_deref(),
        Some(PLACE_NAME)
    );
    assert_eq!(atlas.moderated_place_name(pending).await.unwrap(), None);

    assert!(atlas.add_like(member.id, moderated).await.unwrap());
    assert!(!atlas.add_like(member.id, moderated).await.unwrap());
    let likes = atlas.likes(Some(member.id), &[moderated]).await.unwrap();
    assert_eq!(likes[&moderated].count, 1);
    assert!(likes[&moderated].liked_by_viewer);

    assert!(atlas.remove_like(member.id, moderated).await.unwrap());
    assert!(!atlas.remove_like(member.id, moderated).await.unwrap());
    assert!(atlas.likes(None, &[moderated]).await.unwrap().is_empty());
    clean(&pool).await;
}
