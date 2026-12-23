#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Spinning now on the member's own collections and on the community. On the PostgreSQL 17 of
//! TEST_DATABASE_URL (tools/test_db.sh). The database is shared with the other tests: every
//! album here has a genre of its own, and the assertions only count albums of that genre.

use std::collections::BTreeSet;
use std::time::Duration;

use sqlx::PgPool;
use time::OffsetDateTime;
use uuid::Uuid;
use vinylkeeper_application::signup::{NewMember, SignupRepository};
use vinylkeeper_application::spinning_now::SpinningNowService;
use vinylkeeper_domain::spinning::{Shuffle, SpinningAlbum, SpinningFilters, SpinningScope};
use vinylkeeper_infrastructure::db::{DbSettings, pool};
use vinylkeeper_infrastructure::members::PgMemberRepository;
use vinylkeeper_infrastructure::spinning_now::PgSpinningNowRepository;

const ME: &str = "spinning.me";
const PUBLIC_OWNER: &str = "spinning.public";
const PRIVATE_OWNER: &str = "spinning.private";
const PAGES_OWNER: &str = "spinning.pages";
/// Albums of these tests only, far from the ids of the seeds and of the other tests
const FIRST_ALBUM: i32 = 900_201;
const PAGES_FIRST_ALBUM: i32 = 900_231;
const GENRE: &str = "Spinning test genre";
const PAGES_GENRE: &str = "Spinning pages genre";

/// The test database, emptied of what a test left there before: its members (their collections
/// and wishes go with them) and its ten albums from `first_album`
async fn database(members: &[&str], first_album: i32) -> PgPool {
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
        // Found by name: reference ids depend on the order each database received them
        "INSERT INTO external_sources (name) VALUES ('discogs') ON CONFLICT (name) DO NOTHING",
        "INSERT INTO entity_types (name) VALUES ('album'), ('artist') ON CONFLICT (name) DO NOTHING",
        "INSERT INTO moods (name, description) VALUES ('calm', 'Calm') ON CONFLICT (name) DO NOTHING",
    ] {
        sqlx::query(statement).execute(&pool).await.unwrap();
    }
    sqlx::query("DELETE FROM users WHERE username = ANY($1)")
        .bind(members)
        .execute(&pool)
        .await
        .unwrap();
    sqlx::query("DELETE FROM albums WHERE id BETWEEN $1 AND $1 + 9")
        .bind(first_album)
        .execute(&pool)
        .await
        .unwrap();
    pool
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

/// The album `id` of that genre, with that master
async fn album(pool: &PgPool, id: i32, genre: &str, master: Option<&str>) -> i32 {
    sqlx::query(
        "INSERT INTO albums (id, external_album_id, title, external_master_id, genres, \
         release_year, external_source_id) SELECT $1, $2, $3, $4, ARRAY[$5], 1975, id \
         FROM external_sources WHERE name = 'discogs'",
    )
    .bind(id)
    .bind(format!("99420{id}"))
    .bind(format!("Artist - Album {id}"))
    .bind(master)
    .bind(genre)
    .execute(pool)
    .await
    .unwrap();
    id
}

async fn collection(pool: &PgPool, owner: i32, name: &str, public: bool, albums: &[i32]) -> i32 {
    let id: i32 = sqlx::query_scalar(
        "INSERT INTO collections (name, is_public, owner_id) VALUES ($1, $2, $3) RETURNING id",
    )
    .bind(name)
    .bind(public)
    .bind(owner)
    .fetch_one(pool)
    .await
    .unwrap();
    for album in albums {
        sqlx::query("INSERT INTO collection_album (collection_id, album_id) VALUES ($1, $2)")
            .bind(id)
            .bind(album)
            .execute(pool)
            .await
            .unwrap();
    }
    id
}

async fn wish(pool: &PgPool, member: i32, album: i32) {
    sqlx::query(
        "INSERT INTO wishlist (user_id, external_id, entity_type_id, external_source_id, title) \
         SELECT $1, a.external_album_id, et.id, a.external_source_id, a.title \
         FROM albums a, entity_types et WHERE a.id = $2 AND et.name = 'album'",
    )
    .bind(member)
    .bind(album)
    .execute(pool)
    .await
    .unwrap();
}

/// The albums of the test genre only, within the scope
fn filters(scope: SpinningScope) -> SpinningFilters {
    SpinningFilters::validate(
        Vec::new(),
        Vec::new(),
        vec![GENRE.to_owned()],
        Vec::new(),
        50,
    )
    .unwrap()
    .within(scope)
}

fn ids(albums: &[SpinningAlbum]) -> BTreeSet<i32> {
    albums.iter().map(|album| album.id).collect()
}

const COMMUNITY: SpinningScope = SpinningScope::Community { hide_owned: false };
const NOT_OWNED: SpinningScope = SpinningScope::Community { hide_owned: true };

#[tokio::test]
async fn the_community_is_what_members_already_show() {
    let pool = database(&[ME, PUBLIC_OWNER, PRIVATE_OWNER], FIRST_ALBUM).await;
    let me = member(&pool, ME).await;
    let public_owner = member(&pool, PUBLIC_OWNER).await;
    let private_owner = member(&pool, PRIVATE_OWNER).await;

    let mine_private = album(&pool, FIRST_ALBUM, GENRE, Some("spin-work-1")).await;
    let mine_plain = album(&pool, FIRST_ALBUM + 1, GENRE, None).await;
    let mine_public = album(&pool, FIRST_ALBUM + 2, GENRE, None).await;
    // Another pressing of the work I keep in my private collection
    let same_work = album(&pool, FIRST_ALBUM + 3, GENRE, Some("spin-work-1")).await;
    let public_only = album(&pool, FIRST_ALBUM + 4, GENRE, None).await;
    let wished = album(&pool, FIRST_ALBUM + 5, GENRE, None).await;
    let shown_and_wished = album(&pool, FIRST_ALBUM + 6, GENRE, None).await;
    let hidden_private = album(&pool, FIRST_ALBUM + 7, GENRE, None).await;
    let hidden_wish = album(&pool, FIRST_ALBUM + 8, GENRE, None).await;
    let other_private = album(&pool, FIRST_ALBUM + 9, GENRE, None).await;

    let shelf = collection(&pool, me, "Spin shelf", false, &[mine_private, mine_plain]).await;
    collection(&pool, me, "Spin front", true, &[mine_public]).await;
    collection(
        &pool,
        public_owner,
        "Their public",
        true,
        &[same_work, public_only, shown_and_wished],
    )
    .await;
    collection(
        &pool,
        public_owner,
        "Their private",
        false,
        &[other_private],
    )
    .await;
    wish(&pool, public_owner, wished).await;
    wish(&pool, public_owner, shown_and_wished).await;
    // Without a public collection, neither the collection nor the wishlist is shown to anyone
    collection(&pool, private_owner, "Hidden", false, &[hidden_private]).await;
    wish(&pool, private_owner, hidden_wish).await;
    sqlx::query("UPDATE albums SET genres = ARRAY[$1, 'Jazz'] WHERE id = $2")
        .bind(GENRE)
        .bind(public_only)
        .execute(&pool)
        .await
        .unwrap();
    sqlx::query(
        "INSERT INTO album_moods (album_id, mood_id, source) SELECT $1, id, 'rule' FROM moods \
         WHERE name = 'calm'",
    )
    .bind(public_only)
    .execute(&pool)
    .await
    .unwrap();

    let service = SpinningNowService::new(PgSpinningNowRepository::new(pool.clone()));

    // My own records: a work counted once, whatever the visibility of the collection
    let (total, picked) = service
        .pick(me, filters(SpinningScope::Mine), 50, None)
        .await
        .unwrap();
    assert_eq!(total, 3);
    assert_eq!(
        ids(&picked),
        BTreeSet::from([mine_private, mine_plain, mine_public])
    );

    // The community: public collections, mine included, and the wishlists shown with them. One
    // card per work, a wish already shown in a collection included once.
    let (total, picked) = service
        .pick(me, filters(COMMUNITY), 50, None)
        .await
        .unwrap();
    assert_eq!(total, 5);
    assert_eq!(
        ids(&picked),
        BTreeSet::from([
            mine_public,
            same_work,
            public_only,
            wished,
            shown_and_wished
        ])
    );
    // A work I own says where I keep it; no collection of anybody else is ever named
    for album in &picked {
        let names: Vec<&str> = album.collections.iter().map(|c| c.name.as_str()).collect();
        match album.id {
            id if id == same_work => assert_eq!(names, ["Spin shelf"]),
            id if id == mine_public => assert_eq!(names, ["Spin front"]),
            _ => assert!(names.is_empty(), "{names:?}"),
        }
    }

    // Without what I already have
    let (total, picked) = service
        .pick(me, filters(NOT_OWNED), 50, None)
        .await
        .unwrap();
    assert_eq!(total, 3);
    assert_eq!(
        ids(&picked),
        BTreeSet::from([public_only, wished, shown_and_wished])
    );

    // The community has no collection to choose from: the ids sent are dropped
    let chosen = SpinningFilters::validate(
        Vec::new(),
        Vec::new(),
        vec![GENRE.to_owned()],
        vec![i64::from(shelf)],
        50,
    )
    .unwrap();
    let (total, _) = service
        .pick(me, chosen.clone().within(SpinningScope::Mine), 50, None)
        .await
        .unwrap();
    assert_eq!(total, 2);
    let (total, _) = service
        .pick(me, chosen.within(COMMUNITY), 50, None)
        .await
        .unwrap();
    assert_eq!(total, 5);

    // The other filters still apply
    let calm = SpinningFilters::validate(
        vec!["calm".to_owned()],
        vec![1970],
        vec![GENRE.to_owned()],
        Vec::new(),
        50,
    )
    .unwrap()
    .within(COMMUNITY);
    let (total, picked) = service.pick(me, calm, 50, None).await.unwrap();
    assert_eq!((total, ids(&picked)), (1, BTreeSet::from([public_only])));

    // The options count within the scope; the collections listed are always mine
    let options = service.options(me, COMMUNITY).await.unwrap();
    let genre_count = |genres: &[vinylkeeper_domain::spinning::LabelCount]| {
        genres
            .iter()
            .find(|genre| genre.label == GENRE)
            .map(|genre| genre.count)
    };
    assert_eq!(genre_count(&options.genres), Some(5));
    let names: Vec<&str> = options
        .collections
        .iter()
        .map(|c| c.name.as_str())
        .collect();
    assert_eq!(names, ["Spin front", "Spin shelf"]);
    assert_eq!(
        genre_count(&service.options(me, NOT_OWNED).await.unwrap().genres),
        Some(3)
    );
    let mine = service.options(me, SpinningScope::Mine).await.unwrap();
    assert_eq!(genre_count(&mine.genres), Some(3));
    assert_eq!(mine.total_albums, 3);

    // A member who shows nothing still finds the community
    let (total, _) = service
        .pick(private_owner, filters(SpinningScope::Mine), 50, None)
        .await
        .unwrap();
    assert_eq!(total, 1);
    let (total, _) = service
        .pick(private_owner, filters(COMMUNITY), 50, None)
        .await
        .unwrap();
    assert_eq!(total, 5);
}

#[tokio::test]
async fn the_pages_of_a_shuffle_never_repeat_a_record() {
    let pool = database(&[PAGES_OWNER], PAGES_FIRST_ALBUM).await;
    let owner = member(&pool, PAGES_OWNER).await;
    let mut albums = Vec::new();
    for offset in 0..7 {
        albums.push(album(&pool, PAGES_FIRST_ALBUM + offset, PAGES_GENRE, None).await);
    }
    collection(&pool, owner, "Pages", true, &albums).await;
    let service = SpinningNowService::new(PgSpinningNowRepository::new(pool.clone()));
    let only_pages = |scope| {
        SpinningFilters::validate(
            Vec::new(),
            Vec::new(),
            vec![PAGES_GENRE.to_owned()],
            Vec::new(),
            3,
        )
        .unwrap()
        .within(scope)
    };

    for scope in [SpinningScope::Mine, COMMUNITY] {
        let mut seen = Vec::new();
        for page in 1..=3 {
            let shuffle = Shuffle::new("seed42", page).unwrap();
            let (total, picked) = service
                .pick(owner, only_pages(scope), 3, Some(shuffle))
                .await
                .unwrap();
            assert_eq!(total, 7);
            assert_eq!(picked.len(), if page == 3 { 1 } else { 3 });
            seen.extend(picked.iter().map(|album| album.id));
        }
        seen.sort_unstable();
        assert_eq!(seen, albums, "{scope:?}");

        // The same seed gives the same page, past the last one nothing
        let page = |number| Some(Shuffle::new("seed42", number).unwrap());
        let first = service
            .pick(owner, only_pages(scope), 3, page(1))
            .await
            .unwrap();
        let again = service
            .pick(owner, only_pages(scope), 3, page(1))
            .await
            .unwrap();
        assert_eq!(ids(&first.1), ids(&again.1));
        let past = service
            .pick(owner, only_pages(scope), 3, page(4))
            .await
            .unwrap();
        assert_eq!((past.0, past.1.len()), (7, 0));
    }
}
