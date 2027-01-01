#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The orders of the records, the artists and the wishlist: from A to Z by artist or by album, and
//! by date. On the PostgreSQL 17 of TEST_DATABASE_URL (tools/test_db.sh).

use std::time::Duration;

use sqlx::PgPool;
use time::OffsetDateTime;
use uuid::Uuid;
use vinylkeeper_application::collection_edits::{CollectionEditService, NewCollection};
use vinylkeeper_application::collections::{AddedOrder, CollectionRepository};
use vinylkeeper_application::signup::{NewMember, SignupRepository};
use vinylkeeper_application::wishlist::WishlistRepository;
use vinylkeeper_infrastructure::collection_edits::PgCollectionEditRepository;
use vinylkeeper_infrastructure::collections::PgCollectionRepository;
use vinylkeeper_infrastructure::db::{DbSettings, pool};
use vinylkeeper_infrastructure::members::PgMemberRepository;
use vinylkeeper_infrastructure::wishlist::PgWishlistRepository;

/// Albums and artists of these tests only, far from the ids of the seeds and of the other tests.
/// Each test has its own hundred.
const RECORDS_FIRST: i32 = 910_100;
const TIES_FIRST: i32 = 910_200;
const ARTISTS_FIRST: i32 = 910_300;
const WISHES_FIRST: i32 = 910_400;

async fn database(username: &str, first: i32) -> PgPool {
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
        "INSERT INTO entity_types (name) VALUES ('album'), ('artist') ON CONFLICT (name) DO NOTHING",
    ] {
        sqlx::query(statement).execute(&pool).await.unwrap();
    }
    clean(&pool, username, first).await;
    pool
}

async fn clean(pool: &PgPool, username: &str, first: i32) {
    sqlx::query("DELETE FROM users WHERE username = $1")
        .bind(username)
        .execute(pool)
        .await
        .unwrap();
    for statement in [
        "DELETE FROM albums WHERE id BETWEEN $1 AND $1 + 99",
        "DELETE FROM artists WHERE id BETWEEN $1 AND $1 + 99",
    ] {
        sqlx::query(statement)
            .bind(first)
            .execute(pool)
            .await
            .unwrap();
    }
}

async fn member(pool: &PgPool, username: &str) -> i32 {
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
        .id
}

async fn album(pool: &PgPool, id: i32, title: Option<&str>, master: Option<&str>) {
    sqlx::query(
        "INSERT INTO albums (id, external_album_id, title, external_master_id, \
         external_source_id) SELECT $1, $2, $3, $4, id FROM external_sources \
         WHERE name = 'discogs'",
    )
    .bind(id)
    .bind(format!("99{id}"))
    .bind(title)
    .bind(master)
    .execute(pool)
    .await
    .unwrap();
}

/// A collection of these albums and artists, added one minute after the other
async fn collection(pool: &PgPool, owner_id: i32, albums: &[i32], artists: &[i32]) -> i32 {
    let id = CollectionEditService::new(PgCollectionEditRepository::new(pool.clone()))
        .create(
            owner_id,
            &NewCollection {
                name: "Sorted".to_owned(),
                description: None,
                is_public: false,
                mood_id: None,
                album_ids: albums.iter().copied().map(i64::from).collect(),
                artist_ids: artists.iter().copied().map(i64::from).collect(),
            },
        )
        .await
        .unwrap();
    for (statement, items) in [
        (
            "UPDATE collection_album SET created_at = now() + $3 * interval '1 minute' \
             WHERE collection_id = $1 AND album_id = $2",
            albums,
        ),
        (
            "UPDATE collection_artist SET created_at = now() + $3 * interval '1 minute' \
             WHERE collection_id = $1 AND artist_id = $2",
            artists,
        ),
    ] {
        for (minute, item) in (0_i32..).zip(items) {
            sqlx::query(statement)
                .bind(id)
                .bind(item)
                .bind(minute)
                .execute(pool)
                .await
                .unwrap();
        }
    }
    id
}

#[tokio::test]
async fn records_sort_by_artist_or_by_album_as_their_cards_show_them() {
    let username = "sorted.records";
    let first = RECORDS_FIRST;
    let pool = database(username, first).await;
    let owner = member(&pool, username).await;
    let titles = [
        Some("zz top - Eliminator"),
        Some("The Beatles - Help!"),
        Some("Étienne Daho - Éden"),
        None,
        Some("ABBA - The Album"),
        Some("Trust - Live - Paris By Night"),
        Some("Sans séparateur"),
        Some("Eminem - Encore"),
        Some(""),
        Some("ABBA - Arrival"),
        Some("Foo - Bar"),
    ];
    let mut ids = Vec::new();
    for (id, title) in (first..).zip(titles) {
        // Foo belongs to a work of two pressings
        let master = (title == Some("Foo - Bar")).then_some("910100");
        album(&pool, id, title, master).await;
        ids.push(id);
    }
    // Added last: the work keeps the title of its first pressing
    album(&pool, first + 50, Some("AAA - AAA"), Some("910100")).await;
    ids.push(first + 50);
    let id = collection(&pool, owner, &ids, &[]).await;

    let repository = PgCollectionRepository::new(pool.clone());
    let sorted = async |order| {
        let keys = repository.work_keys(id, order, 50, 0).await.unwrap();
        keys.iter()
            .map(|key| match key.strip_prefix("release:") {
                Some(album) => {
                    let index = album.parse::<i32>().unwrap() - first;
                    titles[usize::try_from(index).unwrap()].unwrap_or("none")
                }
                None => "Foo - Bar",
            })
            .collect::<Vec<_>>()
    };

    assert_eq!(
        sorted(AddedOrder::Artist).await,
        [
            "ABBA - Arrival",
            "ABBA - The Album",
            "Eminem - Encore",
            "Étienne Daho - Éden",
            "Foo - Bar",
            "Sans séparateur",
            "The Beatles - Help!",
            "Trust - Live - Paris By Night",
            "zz top - Eliminator",
            "none",
            "",
        ]
    );
    assert_eq!(
        sorted(AddedOrder::Title).await,
        [
            "ABBA - Arrival",
            "Foo - Bar",
            "Étienne Daho - Éden",
            "zz top - Eliminator",
            "Eminem - Encore",
            "The Beatles - Help!",
            "Trust - Live - Paris By Night",
            "Sans séparateur",
            "ABBA - The Album",
            "none",
            "",
        ]
    );
    let oldest = sorted(AddedOrder::Oldest).await;
    assert_eq!(oldest[0], "zz top - Eliminator");
    assert_eq!(oldest[10], "Foo - Bar");
    let newest = sorted(AddedOrder::Newest).await;
    assert_eq!(newest[0], "Foo - Bar");
    assert_eq!(newest[10], "zz top - Eliminator");
    clean(&pool, username, first).await;
}

#[tokio::test]
async fn pages_of_records_with_one_title_neither_repeat_nor_miss_any() {
    let username = "sorted.ties";
    let first = TIES_FIRST;
    let pool = database(username, first).await;
    let owner = member(&pool, username).await;
    let ids: Vec<i32> = (first..first + 10).collect();
    for id in &ids {
        album(&pool, *id, Some("Various - Untitled"), None).await;
    }
    let id = collection(&pool, owner, &ids, &[]).await;

    let repository = PgCollectionRepository::new(pool.clone());
    for order in [AddedOrder::Artist, AddedOrder::Title] {
        let mut keys = Vec::new();
        for offset in [0, 3, 6, 9] {
            keys.extend(repository.work_keys(id, order, 3, offset).await.unwrap());
        }
        keys.sort();
        let expected: Vec<String> = ids.iter().map(|id| format!("release:{id}")).collect();
        assert_eq!(keys, expected);
    }
    clean(&pool, username, first).await;
}

#[tokio::test]
async fn artists_sort_by_their_whole_name() {
    let username = "sorted.artists";
    let first = ARTISTS_FIRST;
    let pool = database(username, first).await;
    let owner = member(&pool, username).await;
    let names = ["zz top", "The Who", "Étienne Daho", "Eminem", "Foo"];
    let mut ids = Vec::new();
    for (id, name) in (first..).zip(names) {
        sqlx::query(
            "INSERT INTO artists (id, external_artist_id, title, external_source_id) \
             SELECT $1, $2, $3, id FROM external_sources WHERE name = 'discogs'",
        )
        .bind(id)
        .bind(format!("99{id}"))
        .bind(name)
        .execute(&pool)
        .await
        .unwrap();
        ids.push(id);
    }
    let id = collection(&pool, owner, &[], &ids).await;

    let repository = PgCollectionRepository::new(pool.clone());
    let sorted = async |order| {
        let artists = repository.artists(id, order, 50, 0).await.unwrap();
        artists
            .into_iter()
            .filter_map(|artist| artist.title)
            .collect::<Vec<_>>()
    };
    let a_to_z = ["Eminem", "Étienne Daho", "Foo", "The Who", "zz top"];
    assert_eq!(sorted(AddedOrder::Artist).await, a_to_z);
    assert_eq!(sorted(AddedOrder::Title).await, a_to_z);
    assert_eq!(sorted(AddedOrder::Oldest).await, names);
    clean(&pool, username, first).await;
}

#[tokio::test]
async fn wishes_sort_like_the_records_and_never_split_an_artist() {
    let username = "sorted.wishes";
    let first = WISHES_FIRST;
    let pool = database(username, first).await;
    let owner = member(&pool, username).await;
    // Two wanted pressings of one work: the first wish names the card
    for id in [first, first + 1] {
        album(&pool, id, None, Some("910400")).await;
    }
    let wishes = [
        (first, "album", "Foo - Zebra"),
        (first + 1, "album", "AAA - AAA"),
        (first + 2, "album", "The Beatles - Help!"),
        (first + 3, "artist", "Duo - Alpha"),
        (first + 4, "album", "zz top - Afterburner"),
        (first + 5, "album", "Étienne Daho - Mythomane"),
    ];
    for (minute, (id, kind, title)) in (0_i32..).zip(wishes) {
        sqlx::query(
            "INSERT INTO wishlist (user_id, external_id, entity_type_id, external_source_id, \
             title, created_at) SELECT $1, $2, et.id, es.id, $4, \
             now() + $5 * interval '1 minute' FROM entity_types et, external_sources es \
             WHERE et.name = $3 AND es.name = 'discogs'",
        )
        .bind(owner)
        .bind(format!("99{id}"))
        .bind(kind)
        .bind(title)
        .bind(minute)
        .execute(&pool)
        .await
        .unwrap();
    }

    let repository = PgWishlistRepository::new(pool.clone());
    let sorted = async |search, order| {
        let cards = repository.cards(owner, search, order, 50, 0).await.unwrap();
        cards.into_iter().map(|card| card.title).collect::<Vec<_>>()
    };
    assert_eq!(
        sorted(None, AddedOrder::Artist).await,
        [
            "Duo - Alpha",
            "Étienne Daho - Mythomane",
            "Foo - Zebra",
            "The Beatles - Help!",
            "zz top - Afterburner",
        ]
    );
    assert_eq!(
        sorted(None, AddedOrder::Title).await,
        [
            "zz top - Afterburner",
            "Duo - Alpha",
            "The Beatles - Help!",
            "Étienne Daho - Mythomane",
            "Foo - Zebra",
        ]
    );
    assert_eq!(
        sorted(Some("z"), AddedOrder::Title).await,
        ["zz top - Afterburner", "Foo - Zebra"]
    );
    assert_eq!(sorted(None, AddedOrder::Oldest).await[0], "Foo - Zebra");
    assert_eq!(
        sorted(None, AddedOrder::Newest).await[0],
        "Étienne Daho - Mythomane"
    );
    clean(&pool, username, first).await;
}
