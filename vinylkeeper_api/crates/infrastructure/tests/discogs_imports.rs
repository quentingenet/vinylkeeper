#![allow(clippy::unwrap_used, clippy::expect_used)]
//! A Discogs import run end to end on the PostgreSQL 17 of TEST_DATABASE_URL
//! (tools/test_db.sh), Discogs replaced by fixed pages: the counters, the rows written, the save
//! made first, and the collection created for an import that fails.
//!
//! One run only: a run takes every queued import of the database under the import lock.

use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;
use time::OffsetDateTime;

use serde_json::{Value, json};
use sqlx::PgPool;
use uuid::Uuid;
use vinylkeeper_application::discogs::{
    Authorization, ClientPace, DiscogsAnswer, DiscogsApi, DiscogsClients, DiscogsError,
};
use vinylkeeper_application::discogs_import::{
    DiscogsImportRepository, DiscogsImportService, ImportConnections, ImportUnit,
};
use vinylkeeper_application::error::AppError;
use vinylkeeper_application::signup::{NewMember, SignupRepository};
use vinylkeeper_domain::discogs_import::{collection_path, wants_path};
use vinylkeeper_domain::user::Member;
use vinylkeeper_infrastructure::db::{DbSettings, pool};
use vinylkeeper_infrastructure::discogs_import::PgDiscogsImportRepository;
use vinylkeeper_infrastructure::members::PgMemberRepository;

const MEMBER: &str = "discogs.import.member";
const DISCOGS_USER: &str = "crate digger";

/// The pool, with the reference rows an import reads
async fn connect() -> PgPool {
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
        // Found by name, as the import finds them: reference ids depend on the order each
        // database received them
        "INSERT INTO external_sources (name) SELECT 'discogs' WHERE NOT EXISTS (SELECT 1 FROM external_sources WHERE name = 'discogs')",
        "INSERT INTO entity_types (name) SELECT n FROM (VALUES ('album'), ('artist')) AS t(n) WHERE NOT EXISTS (SELECT 1 FROM entity_types WHERE name = t.n)",
    ] {
        sqlx::query(statement).execute(&pool).await.unwrap();
    }
    pool
}

/// The pool, without what an earlier run of the import test left
async fn database() -> PgPool {
    let pool = connect().await;
    for statement in [
        "DELETE FROM discogs_imports WHERE status IN ('queued', 'running')",
        "DELETE FROM users WHERE username = 'discogs.import.member'",
        "DELETE FROM albums WHERE external_album_id IN ('91001', '91002', '91003', '91004')",
    ] {
        sqlx::query(statement).execute(&pool).await.unwrap();
    }
    pool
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

/// Discogs as fixed pages: a path not listed is a 404
#[derive(Clone, Default)]
struct Pages(Arc<HashMap<String, Value>>);

impl DiscogsApi for Pages {
    async fn get(&self, path: &str) -> Result<Option<Value>, DiscogsError> {
        Ok(self.0.get(path).cloned())
    }

    async fn fetch(&self, _: &str) -> Result<DiscogsAnswer, DiscogsError> {
        unreachable!("an import only reads pages")
    }
}

impl DiscogsClients for Pages {
    type Client = Pages;

    fn client(&self, _: ClientPace) -> Pages {
        self.clone()
    }

    fn signed_client(&self, _: ClientPace, authorization: Authorization) -> Pages {
        assert_eq!(authorization(), "OAuth signed");
        self.clone()
    }
}

/// The member connected DISCOGS_USER
struct Connected(i32);

impl ImportConnections for Connected {
    async fn authorization_for(
        &self,
        member_id: i32,
    ) -> Result<Option<(String, Authorization)>, AppError> {
        let authorization: Authorization = Arc::new(|| "OAuth signed".to_owned());
        Ok((member_id == self.0).then(|| (DISCOGS_USER.to_owned(), authorization)))
    }

    async fn connected_username(&self, member_id: i32) -> Result<Option<String>, AppError> {
        Ok((member_id == self.0).then(|| DISCOGS_USER.to_owned()))
    }
}

fn release(id: i64, format: &str, master: i64) -> Value {
    json!({
        "id": id,
        "basic_information": {
            "id": id,
            "master_id": master,
            "title": format!("Record {id}"),
            "year": 1999,
            "artists": [{"name": "Band"}],
            "genres": ["Rock"],
            "styles": ["Punk"],
            "formats": [{"name": format, "qty": "1", "descriptions": ["LP"]}],
            "labels": [{"name": "Label", "catno": format!("CAT-{id}")}],
            "cover_image": format!("https://i.discogs.com/{id}.jpg"),
        }
    })
}

fn page(key: &str, items: Vec<Value>) -> Value {
    json!({"pagination": {"page": 1, "pages": 1, "items": items.len()}, key: items})
}

async fn count(pool: &PgPool, sql: &'static str, id: i32) -> i64 {
    sqlx::query_scalar(sql)
        .bind(id)
        .fetch_one(pool)
        .await
        .unwrap()
}

#[tokio::test]
async fn an_import_adds_the_records_and_a_failed_one_removes_its_new_collection() {
    let pool = database().await;
    let member = new_member(&pool).await;
    let shelf: i32 = sqlx::query_scalar(
        "INSERT INTO collections (name, description, is_public, owner_id) \
         VALUES ('Shelf', '', false, $1) RETURNING id",
    )
    .bind(member.id)
    .fetch_one(&pool)
    .await
    .unwrap();
    // Added by the member, not enriched yet: the import fills it in
    let known: i32 = sqlx::query_scalar(
        "INSERT INTO albums (external_album_id, title, external_source_id) \
         SELECT '91001', 'Typed title', id FROM external_sources WHERE name = 'discogs' \
         RETURNING id",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    sqlx::query(
        "WITH added AS (INSERT INTO collection_album \
             (collection_id, album_id, created_at, updated_at, pressing_confirmed) \
             VALUES ($1, $2, now(), now(), true) RETURNING album_id) \
         INSERT INTO collection_album_copies (collection_id, album_id, created_at, updated_at) \
         SELECT $1, album_id, now(), now() FROM added",
    )
    .bind(shelf)
    .bind(known)
    .execute(&pool)
    .await
    .unwrap();

    let collection = vec![
        release(91001, "Vinyl", 0),
        release(91002, "Vinyl", 77),
        release(91002, "Vinyl", 77),
        release(91003, "CD", 0),
    ];
    let wants = vec![release(91002, "Vinyl", 77), release(91004, "Vinyl", 0)];
    let pages = Pages(Arc::new(HashMap::from([
        (
            collection_path(DISCOGS_USER, 1, 100),
            page("releases", collection),
        ),
        (wants_path(DISCOGS_USER, 1, 100), page("wants", wants)),
        (
            collection_path(DISCOGS_USER, 1, 1),
            page("releases", vec![json!({})]),
        ),
    ])));
    let service = DiscogsImportService::new(
        PgDiscogsImportRepository::new(pool.clone()),
        pages,
        Arc::new(Connected(member.id)),
    );

    let preview = service.preview(member.id).await.unwrap();
    assert_eq!(preview.items_total, 1);
    // The wantlist page of one item is not served: a 404, told as no wantlist
    assert_eq!(preview.wantlist_items_total, None);
    assert!(!preview.wantlist_private);

    let job = service
        .create(member.id, Some(shelf.into()), true, true)
        .await
        .unwrap();
    assert_eq!(job.status, "queued");
    assert!(!job.created_collection);
    let save_name = job.saved_copy_name.clone().unwrap();
    assert!(save_name.starts_with("SAVE Shelf ("), "{save_name}");
    let busy = service.create(member.id, None, false, false).await;
    assert!(matches!(busy, Err(AppError::InvalidState(_))));

    service.run_queued().await;
    let (done, stalled) = service.latest(member.id).await.unwrap();
    let done = done.unwrap();
    assert!(!stalled);
    assert_eq!(done.status, "done", "{done:?}");
    assert_eq!(done.phase, "wantlist");
    assert_eq!(
        (done.items_total, done.vinyl_found, done.other_formats),
        (4, 2, 1)
    );
    assert_eq!(
        (done.added, done.copies_added, done.already_in_collection),
        (1, 2, 1)
    );
    assert_eq!(
        (
            done.wantlist_vinyl_found,
            done.wantlist_added,
            done.wantlist_owned
        ),
        (2, 1, 1)
    );
    assert!(done.finished_at.is_some());

    let (title, status, catno): (String, String, Option<String>) =
        sqlx::query_as("SELECT title, enrichment_status, catno FROM albums WHERE id = $1")
            .bind(known)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(
        (title.as_str(), status.as_str(), catno.as_deref()),
        ("Band - Record 91001", "ok", Some("CAT-91001"))
    );
    let copies = count(
        &pool,
        "SELECT count(*) FROM collection_album_copies cc JOIN albums a ON a.id = cc.album_id \
         WHERE cc.collection_id = $1 AND a.external_album_id = '91002'",
        shelf,
    )
    .await;
    assert_eq!(copies, 2);
    let save_records = count(
        &pool,
        "SELECT count(*) FROM collection_album ca JOIN collections c ON c.id = ca.collection_id \
         WHERE c.saved_from_collection_id = $1",
        shelf,
    )
    .await;
    assert_eq!(save_records, 1);
    let wished = count(
        &pool,
        "SELECT count(*) FROM wishlist WHERE user_id = $1 AND external_id = '91004'",
        member.id,
    )
    .await;
    assert_eq!(wished, 1);

    // The connected account no longer exists on Discogs: the new collection goes with the import
    let gone = DiscogsImportService::new(
        PgDiscogsImportRepository::new(pool.clone()),
        Pages::default(),
        Arc::new(Connected(member.id)),
    );
    let job = gone.create(member.id, None, false, false).await.unwrap();
    assert!(job.created_collection);
    let created = job.collection_id.unwrap();
    gone.run_queued().await;
    let failed = gone.latest(member.id).await.unwrap().0.unwrap();
    assert_eq!(failed.status, "failed");
    assert_eq!(
        failed.error_message.as_deref(),
        Some("No Discogs user with this name.")
    );
    assert_eq!(failed.collection_id, None);
    let left = count(
        &pool,
        "SELECT count(*) FROM collections WHERE id = $1",
        created,
    )
    .await;
    assert_eq!(left, 0);

    sqlx::query("DELETE FROM users WHERE id = $1")
        .bind(member.id)
        .execute(&pool)
        .await
        .unwrap();
}

/// A failed import removes the collection it created only while nothing is in it: records added
/// by an earlier batch, or by the member meanwhile, keep it
#[tokio::test]
async fn a_created_collection_with_records_is_kept() {
    let pool = connect().await;
    for statement in [
        "DELETE FROM users WHERE username = 'discogs.import.keeper'",
        "DELETE FROM albums WHERE external_album_id = '91005'",
    ] {
        sqlx::query(statement).execute(&pool).await.unwrap();
    }
    let member = PgMemberRepository::new(pool.clone())
        .create(
            NewMember {
                user_uuid: Uuid::new_v4(),
                username: "discogs.import.keeper",
                email: "discogs.import.keeper@example.org",
                password_hash: "hash",
                timezone: "Europe/Paris",
                share_token: "discogs.import.keeper.token",
            },
            OffsetDateTime::now_utc(),
        )
        .await
        .unwrap();
    let new_collection = |name: &'static str| {
        let pool = pool.clone();
        async move {
            sqlx::query_scalar::<_, i32>(
                "INSERT INTO collections (name, description, is_public, owner_id) \
                 VALUES ($1, '', false, $2) RETURNING id",
            )
            .bind(name)
            .bind(member.id)
            .fetch_one(&pool)
            .await
            .unwrap()
        }
    };
    let empty = new_collection("Empty import").await;
    let filled = new_collection("Filled import").await;
    let album: i32 = sqlx::query_scalar(
        "INSERT INTO albums (external_album_id, title, external_source_id) \
         SELECT '91005', 'Kept', id FROM external_sources WHERE name = 'discogs' RETURNING id",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO collection_album (collection_id, album_id, created_at, updated_at) \
         VALUES ($1, $2, now(), now())",
    )
    .bind(filled)
    .bind(album)
    .execute(&pool)
    .await
    .unwrap();

    let repository = PgDiscogsImportRepository::new(pool.clone());
    let mut unit = repository.begin().await.unwrap();
    assert!(unit.delete_empty_collection(empty).await.unwrap());
    assert!(!unit.delete_empty_collection(filled).await.unwrap());
    unit.commit().await.unwrap();
    let left = |id| count(&pool, "SELECT count(*) FROM collections WHERE id = $1", id);
    assert_eq!(left(empty).await, 0);
    assert_eq!(left(filled).await, 1);

    sqlx::query("DELETE FROM users WHERE id = $1")
        .bind(member.id)
        .execute(&pool)
        .await
        .unwrap();
    sqlx::query("DELETE FROM albums WHERE id = $1")
        .bind(album)
        .execute(&pool)
        .await
        .unwrap();
}
