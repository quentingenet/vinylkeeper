#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Blocks between members: the public collections, wishlist and additions of a member leave the
//! community of a member blocked either way, and come back once unblocked. Runs on the
//! PostgreSQL 17 of TEST_DATABASE_URL (tools/test_db.sh).

use std::time::Duration;

use sqlx::PgPool;
use time::OffsetDateTime;
use uuid::Uuid;
use vinylkeeper_application::blocks::BlockService;
use vinylkeeper_application::collections::{CollectionRepository, CollectionService};
use vinylkeeper_application::dashboard::DashboardRepository;
use vinylkeeper_application::error::AppError;
use vinylkeeper_application::signup::{NewMember, SignupRepository};
use vinylkeeper_application::wishlist::WishlistRepository;
use vinylkeeper_domain::user::Member;
use vinylkeeper_infrastructure::blocks::PgBlockRepository;
use vinylkeeper_infrastructure::collections::PgCollectionRepository;
use vinylkeeper_infrastructure::dashboard::PgDashboardRepository;
use vinylkeeper_infrastructure::db::{DbSettings, pool};
use vinylkeeper_infrastructure::members::PgMemberRepository;
use vinylkeeper_infrastructure::wishlist::PgWishlistRepository;

const OWNER: &str = "blocks.owner";
const VIEWER: &str = "blocks.viewer";
/// An album of this test only, far from the ids of the seeds and of the other tests
const ALBUM: i32 = 900_301;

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
        "INSERT INTO roles (name) VALUES ('user') ON CONFLICT (name) DO NOTHING",
        "INSERT INTO external_sources (name) VALUES ('discogs') ON CONFLICT (name) DO NOTHING",
    ] {
        sqlx::query(statement).execute(&pool).await.unwrap();
    }
    // Collections and blocks go with the accounts (ON DELETE CASCADE)
    sqlx::query("DELETE FROM users WHERE username = ANY($1)")
        .bind([OWNER, VIEWER])
        .execute(&pool)
        .await
        .unwrap();
    sqlx::query("DELETE FROM albums WHERE id = $1")
        .bind(ALBUM)
        .execute(&pool)
        .await
        .unwrap();
    pool
}

async fn member(pool: &PgPool, username: &str) -> Member {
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

/// A public collection of the owner holding the album of the test, added just now
async fn public_collection(pool: &PgPool, owner_id: i32) -> i32 {
    sqlx::query(
        "INSERT INTO albums (id, external_album_id, title, external_source_id) \
         SELECT $1, $2, 'Blocks - Album', id FROM external_sources WHERE name = 'discogs'",
    )
    .bind(ALBUM)
    .bind(format!("99430{ALBUM}"))
    .execute(pool)
    .await
    .unwrap();
    let id: i32 = sqlx::query_scalar(
        "INSERT INTO collections (name, is_public, owner_id) VALUES ('Blocks', true, $1) \
         RETURNING id",
    )
    .bind(owner_id)
    .fetch_one(pool)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO collection_album (collection_id, album_id, updated_at) \
         VALUES ($1, $2, now() + interval '1 day')",
    )
    .bind(id)
    .bind(ALBUM)
    .execute(pool)
    .await
    .unwrap();
    id
}

async fn likes(pool: &PgPool, collection_id: i32) -> i64 {
    sqlx::query_scalar("SELECT count(*) FROM likes WHERE collection_id = $1")
        .bind(collection_id)
        .fetch_one(pool)
        .await
        .unwrap()
}

/// What the viewer sees of the owner: the collection page, a like, the community count of
/// public collections, the wishlist, and the latest addition
struct Seen {
    page: bool,
    like: bool,
    community: i64,
    wishlist: bool,
    latest_addition: bool,
}

async fn seen(pool: &PgPool, viewer: &Member, owner: &Member, collection_id: i32) -> Seen {
    let collections = CollectionService::new(PgCollectionRepository::new(pool.clone()));
    let not_found = |result: Result<(), AppError>| match result {
        Ok(()) => true,
        Err(AppError::ResourceNotFound { .. }) => false,
        Err(error) => panic!("unexpected {error:?}"),
    };
    let page = not_found(
        collections
            .details(viewer.id, collection_id)
            .await
            .map(drop),
    );
    let like = not_found(collections.like(viewer.id, collection_id).await.map(drop));
    if like {
        collections.unlike(viewer.id, collection_id).await.unwrap();
    }
    let dashboard = PgDashboardRepository::new(pool.clone());
    let latest = dashboard.latest_album(viewer.id).await.unwrap();
    let recent = dashboard.recent_albums(viewer.id, None, 100).await.unwrap();
    let shown_latest = latest.is_some_and(|album| album.id == ALBUM);
    assert_eq!(
        shown_latest,
        recent.iter().any(|album| album.id == ALBUM),
        "the latest addition and the recent ones agree"
    );
    Seen {
        page,
        like,
        community: PgCollectionRepository::new(pool.clone())
            .count_public_collections(viewer.id)
            .await
            .unwrap(),
        wishlist: PgWishlistRepository::new(pool.clone())
            .shows_wishlist_to(owner.id, viewer.id)
            .await
            .unwrap(),
        latest_addition: shown_latest,
    }
}

#[tokio::test]
async fn a_block_hides_both_members_from_each_other_until_lifted() {
    let pool = database().await;
    let owner = member(&pool, OWNER).await;
    let viewer = member(&pool, VIEWER).await;
    let collection_id = public_collection(&pool, owner.id).await;
    let blocks = BlockService::new(PgBlockRepository::new(pool.clone()));

    let before = seen(&pool, &viewer, &owner, collection_id).await;
    assert!(before.page && before.like && before.wishlist && before.latest_addition);
    let collections = CollectionService::new(PgCollectionRepository::new(pool.clone()));
    collections.like(viewer.id, collection_id).await.unwrap();

    for (blocker, blocked) in [(&viewer, &owner), (&owner, &viewer)] {
        blocks.block(blocker.id, &blocked.user_uuid).await.unwrap();
        assert_eq!(
            likes(&pool, collection_id).await,
            0,
            "the like goes with the block"
        );
        let after = seen(&pool, &viewer, &owner, collection_id).await;
        assert!(!after.page && !after.like && !after.wishlist && !after.latest_addition);
        assert_eq!(after.community, before.community - 1);
        blocks
            .unblock(blocker.id, &blocked.user_uuid)
            .await
            .unwrap();
    }

    // A disabled account is hidden the same way
    let set_active = async |is_active: bool| {
        sqlx::query("UPDATE users SET is_active = $2 WHERE id = $1")
            .bind(owner.id)
            .bind(is_active)
            .execute(&pool)
            .await
            .unwrap();
    };
    set_active(false).await;
    let disabled = seen(&pool, &viewer, &owner, collection_id).await;
    assert!(!disabled.page && !disabled.like && !disabled.wishlist && !disabled.latest_addition);
    assert_eq!(disabled.community, before.community - 1);
    set_active(true).await;

    let lifted = seen(&pool, &viewer, &owner, collection_id).await;
    assert!(lifted.page && lifted.like && lifted.wishlist && lifted.latest_addition);
    assert_eq!(lifted.community, before.community);
    // The owner still sees their own collection
    assert!(seen(&pool, &owner, &owner, collection_id).await.page);
}

#[tokio::test]
async fn members_list_whom_they_blocked_and_admins_every_block() {
    let pool = database_for_lists().await;
    let blocker = member(&pool, LIST_BLOCKER).await;
    let blocked = member(&pool, LIST_BLOCKED).await;
    let blocks = BlockService::new(PgBlockRepository::new(pool.clone()));
    blocks.block(blocker.id, &blocked.user_uuid).await.unwrap();
    blocks.block(blocker.id, &blocked.user_uuid).await.unwrap();

    let listed = blocks.blocked_by(blocker.id).await.unwrap();
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0].username, LIST_BLOCKED);
    assert_eq!(listed[0].user_uuid, blocked.user_uuid);
    assert!(blocks.blocked_by(blocked.id).await.unwrap().is_empty());
    assert!(blocks.latest().await.unwrap().iter().any(|block| {
        block.blocker_username == LIST_BLOCKER && block.blocked_username == LIST_BLOCKED
    }));

    // The block goes with either account
    sqlx::query("DELETE FROM users WHERE id = $1")
        .bind(blocked.id)
        .execute(&pool)
        .await
        .unwrap();
    assert!(blocks.blocked_by(blocker.id).await.unwrap().is_empty());
}

const LIST_BLOCKER: &str = "blocks.list.blocker";
const LIST_BLOCKED: &str = "blocks.list.blocked";

/// Its own members, so that it runs beside the other test
async fn database_for_lists() -> PgPool {
    let pool = pool(&DbSettings {
        url: std::env::var("TEST_DATABASE_URL").unwrap(),
        max_connections: 2,
        acquire_timeout: Duration::from_secs(7),
        max_lifetime: Duration::from_secs(600),
        statement_timeout_ms: 4000,
        lock_timeout_ms: 1000,
    })
    .unwrap();
    sqlx::query("INSERT INTO roles (name) VALUES ('user') ON CONFLICT (name) DO NOTHING")
        .execute(&pool)
        .await
        .unwrap();
    sqlx::query("DELETE FROM users WHERE username = ANY($1)")
        .bind([LIST_BLOCKER, LIST_BLOCKED])
        .execute(&pool)
        .await
        .unwrap();
    pool
}
