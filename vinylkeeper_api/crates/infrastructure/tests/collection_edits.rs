#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The writes on collections: updated_at left alone when
//! nothing changes, the first copy of each album, and a refused creation leaving nothing behind.
//! CollectionEditService runs on the PostgreSQL 17 of TEST_DATABASE_URL (tools/test_db.sh).

use std::time::Duration;

use sqlx::PgPool;
use time::OffsetDateTime;
use uuid::Uuid;
use vinylkeeper_application::collection_edits::{
    CollectionChanges, CollectionEditService, NewCollection,
};
use vinylkeeper_application::error::AppError;
use vinylkeeper_application::signup::{NewMember, SignupRepository};
use vinylkeeper_domain::user::Member;
use vinylkeeper_infrastructure::collection_edits::PgCollectionEditRepository;
use vinylkeeper_infrastructure::db::{DbSettings, pool};
use vinylkeeper_infrastructure::members::PgMemberRepository;

const OWNER: &str = "cedits.owner";
const OTHER: &str = "cedits.other";
/// Albums and artists of this test only, far from the ids of the seeds
const GOOD_ALBUM: i32 = 900_001;
const BAD_ALBUM: i32 = 900_002;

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
    ] {
        sqlx::query(statement).execute(&pool).await.unwrap();
    }
    pool
}

async fn clean(pool: &PgPool) {
    sqlx::query("DELETE FROM users WHERE username = ANY($1)")
        .bind([OWNER, OTHER])
        .execute(pool)
        .await
        .unwrap();
    sqlx::query("DELETE FROM albums WHERE id = ANY($1)")
        .bind([GOOD_ALBUM, BAD_ALBUM])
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

async fn album(pool: &PgPool, id: i32, external_id: &str) {
    sqlx::query(
        "INSERT INTO albums (id, external_album_id, title, external_source_id) \
         SELECT $1, $2, 'Test album', id FROM external_sources WHERE name = 'discogs'",
    )
    .bind(id)
    .bind(external_id)
    .execute(pool)
    .await
    .unwrap();
}

fn collection(name: &str, album_ids: Vec<i64>) -> NewCollection {
    NewCollection {
        name: name.to_owned(),
        description: None,
        is_public: false,
        mood_id: None,
        album_ids,
        artist_ids: Vec::new(),
    }
}

async fn updated_at(pool: &PgPool, id: i32) -> OffsetDateTime {
    sqlx::query_scalar("SELECT updated_at FROM collections WHERE id = $1")
        .bind(id)
        .fetch_one(pool)
        .await
        .unwrap()
}

async fn count(pool: &PgPool, sql: &'static str, owner_id: i32) -> i64 {
    sqlx::query_scalar(sql)
        .bind(owner_id)
        .fetch_one(pool)
        .await
        .unwrap()
}

#[tokio::test]
async fn edits_touch_updated_at_only_when_something_changes() {
    let pool = database().await;
    clean(&pool).await;
    let owner = new_member(&pool, OWNER).await;
    let other = new_member(&pool, OTHER).await;
    album(&pool, GOOD_ALBUM, "123").await;
    album(&pool, BAD_ALBUM, "r123").await;
    let service = CollectionEditService::new(PgCollectionEditRepository::new(pool.clone()));

    // Each album comes with its first copy
    let id = service
        .create(
            owner.id,
            &collection("Shelf", vec![i64::from(GOOD_ALBUM), 999_999_999]),
        )
        .await
        .unwrap();
    let copies = count(
        &pool,
        "SELECT count(*) FROM collection_album_copies cc JOIN collections c \
         ON c.id = cc.collection_id WHERE c.owner_id = $1",
        owner.id,
    )
    .await;
    assert_eq!(copies, 1);

    // The same values write nothing; a new one moves updated_at
    sqlx::query("UPDATE collections SET updated_at = '2026-01-01 00:00:00+00' WHERE id = $1")
        .bind(id)
        .execute(&pool)
        .await
        .unwrap();
    let seeded = updated_at(&pool, id).await;
    let same = CollectionChanges {
        name: Some(Some(" Shelf ".to_owned())),
        is_public: Some(Some(false)),
        ..CollectionChanges::default()
    };
    service.update(owner.id, id, same).await.unwrap();
    assert_eq!(updated_at(&pool, id).await, seeded);
    let described = CollectionChanges {
        description: Some(Some("New".to_owned())),
        ..CollectionChanges::default()
    };
    service
        .update(owner.id, id, described.clone())
        .await
        .unwrap();
    assert!(updated_at(&pool, id).await > seeded);
    let theirs = service.update(other.id, id, described).await;
    assert!(matches!(theirs, Err(AppError::CollectionForbidden { .. })));

    // An album the response refuses undoes the whole creation
    let refused = service
        .create(
            owner.id,
            &collection("Refused", vec![i64::from(GOOD_ALBUM), i64::from(BAD_ALBUM)]),
        )
        .await;
    assert!(matches!(refused, Err(AppError::Unexpected(_))));
    let left = count(
        &pool,
        "SELECT count(*) FROM collections WHERE owner_id = $1 AND name = 'Refused'",
        owner.id,
    )
    .await;
    assert_eq!(left, 0);
    clean(&pool).await;
}

/// Its own member and album: the tests of this file run at the same time
const SAVER: &str = "cedits.saver";
const SAVED_ALBUM: i32 = 900_003;

async fn clean_saver(pool: &PgPool) {
    sqlx::query("DELETE FROM users WHERE username = $1")
        .bind(SAVER)
        .execute(pool)
        .await
        .unwrap();
    sqlx::query("DELETE FROM albums WHERE id = $1")
        .bind(SAVED_ALBUM)
        .execute(pool)
        .await
        .unwrap();
}

/// What a record and its copies look like in a collection, ids of the copies left out
async fn contents(pool: &PgPool, collection_id: i32) -> Vec<(i32, bool, Option<String>, i64)> {
    sqlx::query_as(
        "SELECT ca.album_id, ca.pressing_confirmed, cc.acquisition_month_year, \
                extract(epoch FROM ca.created_at)::bigint \
         FROM collection_album ca JOIN collection_album_copies cc \
         ON cc.collection_id = ca.collection_id AND cc.album_id = ca.album_id \
         WHERE ca.collection_id = $1 ORDER BY cc.id",
    )
    .bind(collection_id)
    .fetch_all(pool)
    .await
    .unwrap()
}

#[tokio::test]
async fn a_save_copies_the_records_and_a_refused_one_leaves_nothing() {
    let pool = database().await;
    clean_saver(&pool).await;
    let saver = new_member(&pool, SAVER).await;
    album(&pool, SAVED_ALBUM, "456").await;
    let service = CollectionEditService::new(PgCollectionEditRepository::new(pool.clone()));
    let id = service
        .create(saver.id, &collection("Crate", vec![i64::from(SAVED_ALBUM)]))
        .await
        .unwrap();
    for statement in [
        "UPDATE collection_album SET pressing_confirmed = true, \
             created_at = '2025-03-01 10:00:00+00' WHERE collection_id = $1",
        "UPDATE collection_album_copies SET acquisition_month_year = '2020-05' \
             WHERE collection_id = $1",
        "INSERT INTO collection_album_copies (collection_id, album_id, created_at, updated_at) \
             SELECT collection_id, album_id, now(), now() FROM collection_album \
             WHERE collection_id = $1",
    ] {
        sqlx::query(statement)
            .bind(id)
            .execute(&pool)
            .await
            .unwrap();
    }

    let (save_id, name) = service.save_copy(saver.id, id).await.unwrap();
    assert!(name.starts_with("SAVE Crate ("));
    assert_eq!(contents(&pool, save_id).await, contents(&pool, id).await);
    assert_eq!(contents(&pool, save_id).await.len(), 2);
    let is_public: bool = sqlx::query_scalar("SELECT is_public FROM collections WHERE id = $1")
        .bind(save_id)
        .fetch_one(&pool)
        .await
        .unwrap();
    assert!(!is_public);
    assert!(matches!(
        service.save_copy(saver.id, id).await,
        Err(AppError::AlreadySaved { .. })
    ));
    assert!(matches!(
        service.save_copy(saver.id, save_id).await,
        Err(AppError::AlreadyASave { .. })
    ));

    // The name cut before its space and stripped is taken: the constraint refuses the save
    let long = service
        .create(
            saver.id,
            &collection(&format!("{} b", "a".repeat(244)), Vec::new()),
        )
        .await
        .unwrap();
    service
        .create(
            saver.id,
            &collection(&format!("SAVE {}", "a".repeat(244)), Vec::new()),
        )
        .await
        .unwrap();
    assert!(matches!(
        service.save_copy(saver.id, long).await,
        Err(AppError::Duplicate { field: "name", .. })
    ));
    let saves = count(
        &pool,
        "SELECT count(*) FROM collections WHERE owner_id = $1 \
         AND saved_from_collection_id IS NOT NULL",
        saver.id,
    )
    .await;
    assert_eq!(saves, 1);
    clean_saver(&pool).await;
}
