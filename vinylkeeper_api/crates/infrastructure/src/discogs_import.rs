//! Imports of Discogs collections and the rows they write, with the queries of
//! app/repositories/discogs_import_repository.py and the import lock of discogs_import_service.py.

use std::collections::{HashMap, HashSet};

use sqlx::error::ErrorKind;
use sqlx::{Acquire, FromRow, PgPool, Postgres, Transaction};
use time::OffsetDateTime;
use vinylkeeper_application::discogs_import::{
    DiscogsImportRepository, ImportJob, ImportUnit, NewImport, NewWish, OwnedCollection,
};
use vinylkeeper_application::enrichment::{AlbumTags, ReleaseValues};
use vinylkeeper_application::error::AppError;
use vinylkeeper_domain::discogs::EntityKind;
use vinylkeeper_domain::discogs_import::IMPORT_LOCK_KEY;
use vinylkeeper_domain::moods::MoodRules;

use crate::advisory_lock::AdvisoryLock;
use crate::{catalog, collection_edits};

/// Every column of discogs_imports, in the order of JobRow
macro_rules! job_columns {
    () => {
        "id, user_id, collection_id, discogs_username, saved_copy_collection_id, \
         saved_copy_name, created_collection, status, pages_total, pages_done, items_total, \
         vinyl_found, other_formats, added, copies_added, already_in_collection, \
         other_pressings, in_other_collections, include_wantlist, phase, wantlist_items_total, \
         wantlist_vinyl_found, wantlist_other_formats, wantlist_added, \
         wantlist_already_in_wishlist, wantlist_owned, wantlist_other_pressings_owned, \
         wantlist_error, error_message, created_at, updated_at, finished_at"
    };
}

/// What a run changes on its job. The collection is left out: it is set to NULL by the database
/// when the member deletes it.
macro_rules! save_job {
    () => {
        "UPDATE discogs_imports SET status = $2, phase = $3, pages_total = $4, pages_done = $5, \
         items_total = $6, vinyl_found = $7, other_formats = $8, added = $9, \
         copies_added = $10, already_in_collection = $11, other_pressings = $12, \
         in_other_collections = $13, wantlist_items_total = $14, wantlist_vinyl_found = $15, \
         wantlist_other_formats = $16, wantlist_added = $17, \
         wantlist_already_in_wishlist = $18, wantlist_owned = $19, \
         wantlist_other_pressings_owned = $20, wantlist_error = $21, error_message = $22, \
         finished_at = $23, updated_at = now() WHERE id = $1"
    };
}

#[derive(FromRow)]
struct JobRow {
    id: i32,
    user_id: i32,
    collection_id: Option<i32>,
    discogs_username: String,
    saved_copy_collection_id: Option<i32>,
    saved_copy_name: Option<String>,
    created_collection: bool,
    status: String,
    pages_total: i32,
    pages_done: i32,
    items_total: i32,
    vinyl_found: i32,
    other_formats: i32,
    added: i32,
    copies_added: i32,
    already_in_collection: i32,
    other_pressings: i32,
    in_other_collections: i32,
    include_wantlist: bool,
    phase: String,
    wantlist_items_total: i32,
    wantlist_vinyl_found: i32,
    wantlist_other_formats: i32,
    wantlist_added: i32,
    wantlist_already_in_wishlist: i32,
    wantlist_owned: i32,
    wantlist_other_pressings_owned: i32,
    wantlist_error: Option<String>,
    error_message: Option<String>,
    created_at: OffsetDateTime,
    updated_at: OffsetDateTime,
    finished_at: Option<OffsetDateTime>,
}

impl From<JobRow> for ImportJob {
    fn from(row: JobRow) -> Self {
        Self {
            id: row.id,
            user_id: row.user_id,
            collection_id: row.collection_id,
            discogs_username: row.discogs_username,
            saved_copy_collection_id: row.saved_copy_collection_id,
            saved_copy_name: row.saved_copy_name,
            created_collection: row.created_collection,
            status: row.status,
            pages_total: row.pages_total,
            pages_done: row.pages_done,
            items_total: row.items_total,
            vinyl_found: row.vinyl_found,
            other_formats: row.other_formats,
            added: row.added,
            copies_added: row.copies_added,
            already_in_collection: row.already_in_collection,
            other_pressings: row.other_pressings,
            in_other_collections: row.in_other_collections,
            include_wantlist: row.include_wantlist,
            phase: row.phase,
            wantlist_items_total: row.wantlist_items_total,
            wantlist_vinyl_found: row.wantlist_vinyl_found,
            wantlist_other_formats: row.wantlist_other_formats,
            wantlist_added: row.wantlist_added,
            wantlist_already_in_wishlist: row.wantlist_already_in_wishlist,
            wantlist_owned: row.wantlist_owned,
            wantlist_other_pressings_owned: row.wantlist_other_pressings_owned,
            wantlist_error: row.wantlist_error,
            error_message: row.error_message,
            created_at: row.created_at,
            updated_at: row.updated_at,
            finished_at: row.finished_at,
        }
    }
}

/// The save_job statement with the values of the job
fn save_job_query(
    job: &ImportJob,
) -> sqlx::query::Query<'_, Postgres, <Postgres as sqlx::Database>::Arguments> {
    sqlx::query(save_job!())
        .bind(job.id)
        .bind(&job.status)
        .bind(&job.phase)
        .bind(job.pages_total)
        .bind(job.pages_done)
        .bind(job.items_total)
        .bind(job.vinyl_found)
        .bind(job.other_formats)
        .bind(job.added)
        .bind(job.copies_added)
        .bind(job.already_in_collection)
        .bind(job.other_pressings)
        .bind(job.in_other_collections)
        .bind(job.wantlist_items_total)
        .bind(job.wantlist_vinyl_found)
        .bind(job.wantlist_other_formats)
        .bind(job.wantlist_added)
        .bind(job.wantlist_already_in_wishlist)
        .bind(job.wantlist_owned)
        .bind(job.wantlist_other_pressings_owned)
        .bind(&job.wantlist_error)
        .bind(&job.error_message)
        .bind(job.finished_at)
}

/// SmallInteger columns: a year is within 1000 and 2999
fn small(year: Option<i32>) -> Option<i16> {
    year.and_then(|year| i16::try_from(year).ok())
}

#[derive(Clone)]
pub struct PgDiscogsImportRepository {
    pool: PgPool,
}

impl PgDiscogsImportRepository {
    pub fn new(pool: PgPool) -> Self {
        Self { pool }
    }
}

impl DiscogsImportRepository for PgDiscogsImportRepository {
    type Unit = PgImportUnit;
    type Lock = AdvisoryLock;

    async fn begin(&self) -> Result<PgImportUnit, AppError> {
        let tx = self.pool.begin().await.map_err(AppError::unexpected)?;
        Ok(PgImportUnit { tx })
    }

    async fn has_active_import(&self, user_id: i32) -> Result<bool, AppError> {
        sqlx::query_scalar(
            "SELECT EXISTS (SELECT 1 FROM discogs_imports \
             WHERE user_id = $1 AND status IN ('queued', 'running'))",
        )
        .bind(user_id)
        .fetch_one(&self.pool)
        .await
        .map_err(AppError::unexpected)
    }

    async fn latest_import(&self, user_id: i32) -> Result<Option<ImportJob>, AppError> {
        let row: Option<JobRow> = sqlx::query_as(concat!(
            "SELECT ",
            job_columns!(),
            " FROM discogs_imports WHERE user_id = $1 ORDER BY id DESC LIMIT 1",
        ))
        .bind(user_id)
        .fetch_optional(&self.pool)
        .await
        .map_err(AppError::unexpected)?;
        Ok(row.map(ImportJob::from))
    }

    async fn job(&self, id: i32) -> Result<Option<ImportJob>, AppError> {
        let row: Option<JobRow> = sqlx::query_as(concat!(
            "SELECT ",
            job_columns!(),
            " FROM discogs_imports WHERE id = $1",
        ))
        .bind(id)
        .fetch_optional(&self.pool)
        .await
        .map_err(AppError::unexpected)?;
        Ok(row.map(ImportJob::from))
    }

    async fn import_labels(
        &self,
        user_id: i32,
        collection_id: Option<i32>,
    ) -> Result<(Option<String>, Option<String>), AppError> {
        sqlx::query_as(
            "SELECT (SELECT username FROM users WHERE id = $1), \
                    (SELECT name FROM collections WHERE id = $2)",
        )
        .bind(user_id)
        .bind(collection_id)
        .fetch_one(&self.pool)
        .await
        .map_err(AppError::unexpected)
    }

    async fn requeue_running(&self) -> Result<u64, AppError> {
        let done = sqlx::query(
            "UPDATE discogs_imports SET status = 'queued', updated_at = now() \
             WHERE status = 'running'",
        )
        .execute(&self.pool)
        .await
        .map_err(AppError::unexpected)?;
        Ok(done.rows_affected())
    }

    async fn next_queued(&self) -> Result<Option<ImportJob>, AppError> {
        let row: Option<JobRow> = sqlx::query_as(concat!(
            "SELECT ",
            job_columns!(),
            " FROM discogs_imports WHERE status = 'queued' ORDER BY id LIMIT 1",
        ))
        .fetch_optional(&self.pool)
        .await
        .map_err(AppError::unexpected)?;
        Ok(row.map(ImportJob::from))
    }

    async fn has_queued(&self) -> Result<bool, AppError> {
        sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM discogs_imports WHERE status = 'queued')")
            .fetch_one(&self.pool)
            .await
            .map_err(AppError::unexpected)
    }

    async fn save_job(&self, job: &ImportJob) -> Result<(), AppError> {
        save_job_query(job)
            .execute(&self.pool)
            .await
            .map_err(AppError::unexpected)?;
        Ok(())
    }

    async fn masters_in_collection(&self, collection_id: i32) -> Result<HashSet<String>, AppError> {
        let masters: Vec<String> = sqlx::query_scalar(
            "SELECT DISTINCT a.external_master_id FROM albums a \
             JOIN collection_album ca ON ca.album_id = a.id \
             WHERE ca.collection_id = $1 AND a.external_master_id IS NOT NULL",
        )
        .bind(collection_id)
        .fetch_all(&self.pool)
        .await
        .map_err(AppError::unexpected)?;
        Ok(masters.into_iter().collect())
    }

    async fn owned_masters(&self, user_id: i32) -> Result<HashSet<String>, AppError> {
        let masters: Vec<String> = sqlx::query_scalar(
            "SELECT DISTINCT a.external_master_id FROM albums a \
             JOIN collection_album ca ON ca.album_id = a.id \
             JOIN collections c ON c.id = ca.collection_id \
             WHERE c.owner_id = $1 AND a.external_master_id IS NOT NULL",
        )
        .bind(user_id)
        .fetch_all(&self.pool)
        .await
        .map_err(AppError::unexpected)?;
        Ok(masters.into_iter().collect())
    }

    async fn try_lock(&self) -> Result<Option<AdvisoryLock>, AppError> {
        AdvisoryLock::try_take(&self.pool, IMPORT_LOCK_KEY).await
    }

    async fn release(&self, lock: AdvisoryLock) {
        lock.release().await;
    }
}

/// One commit of an import. Dropped without commit, the transaction is rolled back.
pub struct PgImportUnit {
    tx: Transaction<'static, Postgres>,
}

impl ImportUnit for PgImportUnit {
    async fn owned_collection(
        &mut self,
        collection_id: i32,
        user_id: i32,
    ) -> Result<Option<OwnedCollection>, AppError> {
        let row: Option<(String, Option<i32>)> = sqlx::query_as(
            "SELECT name, saved_from_collection_id FROM collections \
             WHERE id = $1 AND owner_id = $2",
        )
        .bind(collection_id)
        .bind(user_id)
        .fetch_optional(&mut *self.tx)
        .await
        .map_err(AppError::unexpected)?;
        Ok(row.map(|(name, saved_from)| OwnedCollection { name, saved_from }))
    }

    async fn names_starting_with(
        &mut self,
        owner_id: i32,
        prefix: &str,
    ) -> Result<Vec<String>, AppError> {
        sqlx::query_scalar(
            "SELECT name FROM collections WHERE owner_id = $1 AND starts_with(name, $2)",
        )
        .bind(owner_id)
        .bind(prefix)
        .fetch_all(&mut *self.tx)
        .await
        .map_err(AppError::unexpected)
    }

    async fn create_collection(
        &mut self,
        owner_id: i32,
        name: &str,
        description: &str,
    ) -> Result<i32, AppError> {
        // The share token comes from the default of the column
        sqlx::query_scalar(
            "INSERT INTO collections (name, description, is_public, owner_id) \
             VALUES ($1, $2, false, $3) RETURNING id",
        )
        .bind(name)
        .bind(description)
        .bind(owner_id)
        .fetch_one(&mut *self.tx)
        .await
        .map_err(AppError::unexpected)
    }

    async fn save_of(&mut self, collection_id: i32) -> Result<Option<(i32, String)>, AppError> {
        sqlx::query_as("SELECT id, name FROM collections WHERE saved_from_collection_id = $1")
            .bind(collection_id)
            .fetch_optional(&mut *self.tx)
            .await
            .map_err(AppError::unexpected)
    }

    async fn paris_today(&mut self) -> Result<String, AppError> {
        sqlx::query_scalar("SELECT (now() AT TIME ZONE 'Europe/Paris')::date::text")
            .fetch_one(&mut *self.tx)
            .await
            .map_err(AppError::unexpected)
    }

    async fn save_copy(&mut self, source_id: i32, name: &str) -> Result<i32, AppError> {
        collection_edits::save_copy(&mut self.tx, source_id, name).await
    }

    async fn insert_import(&mut self, import: &NewImport) -> Result<ImportJob, AppError> {
        let (saved_id, saved_name) = import.saved_copy.clone().unzip();
        let row: JobRow = sqlx::query_as(concat!(
            "INSERT INTO discogs_imports (user_id, collection_id, discogs_username, status, ",
            "created_collection, include_wantlist, saved_copy_collection_id, saved_copy_name) ",
            "VALUES ($1, $2, $3, 'queued', $4, $5, $6, $7) RETURNING ",
            job_columns!(),
        ))
        .bind(import.user_id)
        .bind(import.collection_id)
        .bind(&import.discogs_username)
        .bind(import.created_collection)
        .bind(import.include_wantlist)
        .bind(saved_id)
        .bind(saved_name)
        .fetch_one(&mut *self.tx)
        .await
        .map_err(AppError::unexpected)?;
        Ok(row.into())
    }

    async fn source_id(&mut self) -> Result<i32, AppError> {
        catalog::source_id(&mut self.tx).await
    }

    async fn album_entity_type_id(&mut self) -> Result<i32, AppError> {
        catalog::entity_type_id(&mut self.tx, EntityKind::Album).await
    }

    async fn albums_by_external_id(
        &mut self,
        source_id: i32,
        external_ids: &[String],
    ) -> Result<HashMap<String, (i32, bool)>, AppError> {
        let rows: Vec<(String, i32, bool)> = sqlx::query_as(
            "SELECT external_album_id, id, enriched_at IS NULL FROM albums \
             WHERE external_source_id = $1 AND external_album_id = ANY($2)",
        )
        .bind(source_id)
        .bind(external_ids)
        .fetch_all(&mut *self.tx)
        .await
        .map_err(AppError::unexpected)?;
        Ok(rows
            .into_iter()
            .map(|(external_id, id, pending)| (external_id, (id, pending)))
            .collect())
    }

    async fn insert_album(
        &mut self,
        source_id: i32,
        external_id: &str,
        values: &ReleaseValues,
    ) -> Result<(), AppError> {
        sqlx::query(
            "INSERT INTO albums (external_album_id, external_source_id, title, image_url, \
                 external_master_id, release_year, artist_name, genres, styles, original_year, \
                 enrichment_status, country, label, catno, formats, enriched_at) \
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13, $14, $15, now()) \
             ON CONFLICT ON CONSTRAINT uq_external_album_id_source DO NOTHING",
        )
        .bind(external_id)
        .bind(source_id)
        .bind(&values.title)
        .bind(&values.image_url)
        .bind(&values.external_master_id)
        .bind(small(values.release_year))
        .bind(&values.artist_name)
        .bind(&values.genres)
        .bind(&values.styles)
        .bind(small(values.original_year))
        .bind(values.status)
        .bind(&values.edition.country)
        .bind(&values.edition.label)
        .bind(&values.edition.catno)
        .bind(&values.edition.formats)
        .execute(&mut *self.tx)
        .await
        .map_err(AppError::unexpected)?;
        Ok(())
    }

    async fn fill_pending_album(
        &mut self,
        album_id: i32,
        values: &ReleaseValues,
    ) -> Result<(), AppError> {
        sqlx::query(
            "UPDATE albums SET title = coalesce($2, title), image_url = coalesce($3, image_url), \
                 external_master_id = $4, release_year = $5, artist_name = $6, genres = $7, \
                 styles = $8, original_year = $9, enrichment_status = $10, country = $11, \
                 label = $12, catno = $13, formats = $14, enriched_at = now(), \
                 updated_at = now() \
             WHERE id = $1 AND enriched_at IS NULL",
        )
        .bind(album_id)
        .bind(&values.title)
        .bind(&values.image_url)
        .bind(&values.external_master_id)
        .bind(small(values.release_year))
        .bind(&values.artist_name)
        .bind(&values.genres)
        .bind(&values.styles)
        .bind(small(values.original_year))
        .bind(values.status)
        .bind(&values.edition.country)
        .bind(&values.edition.label)
        .bind(&values.edition.catno)
        .bind(&values.edition.formats)
        .execute(&mut *self.tx)
        .await
        .map_err(AppError::unexpected)?;
        Ok(())
    }

    async fn mood_rules(&mut self) -> Result<MoodRules, AppError> {
        let rows: Vec<(String, String, i16)> = sqlx::query_as(
            "SELECT r.tag, m.name, r.weight FROM tag_mood_rules r JOIN moods m ON m.id = r.mood_id",
        )
        .fetch_all(&mut *self.tx)
        .await
        .map_err(AppError::unexpected)?;
        let mut rules = MoodRules::new();
        for (tag, mood, weight) in rows {
            rules
                .entry(tag)
                .or_default()
                .push((mood, i64::from(weight)));
        }
        Ok(rules)
    }

    async fn mood_ids(&mut self) -> Result<HashMap<String, i32>, AppError> {
        let rows: Vec<(String, i32)> = sqlx::query_as("SELECT name, id FROM moods")
            .fetch_all(&mut *self.tx)
            .await
            .map_err(AppError::unexpected)?;
        Ok(rows.into_iter().collect())
    }

    async fn enriched_tags(
        &mut self,
        album_ids: &[i32],
    ) -> Result<Vec<(i32, AlbumTags)>, AppError> {
        let rows: Vec<(i32, Vec<String>, Vec<String>)> = sqlx::query_as(
            "SELECT id, coalesce(styles, '{}'), coalesce(genres, '{}') FROM albums \
             WHERE id = ANY($1) AND enrichment_status IN ('ok', 'pending_master') ORDER BY id",
        )
        .bind(album_ids)
        .fetch_all(&mut *self.tx)
        .await
        .map_err(AppError::unexpected)?;
        Ok(rows
            .into_iter()
            .map(|(id, styles, genres)| (id, AlbumTags { styles, genres }))
            .collect())
    }

    async fn curated(&mut self, album_ids: &[i32]) -> Result<HashSet<i32>, AppError> {
        let ids: Vec<i32> = sqlx::query_scalar(
            "SELECT DISTINCT album_id FROM album_moods \
             WHERE album_id = ANY($1) AND source IN ('llm', 'user')",
        )
        .bind(album_ids)
        .fetch_all(&mut *self.tx)
        .await
        .map_err(AppError::unexpected)?;
        Ok(ids.into_iter().collect())
    }

    async fn replace_rule_moods(&mut self, moods: &[(i32, Vec<i32>)]) -> Result<(), AppError> {
        if moods.is_empty() {
            return Ok(());
        }
        let album_ids: Vec<i32> = moods.iter().map(|(album_id, _)| *album_id).collect();
        sqlx::query("DELETE FROM album_moods WHERE album_id = ANY($1) AND source = 'rule'")
            .bind(&album_ids)
            .execute(&mut *self.tx)
            .await
            .map_err(AppError::unexpected)?;
        let (rows_album, rows_mood): (Vec<i32>, Vec<i32>) = moods
            .iter()
            .flat_map(|(album_id, mood_ids)| mood_ids.iter().map(move |mood| (*album_id, *mood)))
            .unzip();
        if !rows_album.is_empty() {
            sqlx::query(
                "INSERT INTO album_moods (album_id, mood_id, source) \
                 SELECT album_id, mood_id, 'rule' FROM unnest($1::int4[], $2::int4[]) \
                     AS rows (album_id, mood_id)",
            )
            .bind(&rows_album)
            .bind(&rows_mood)
            .execute(&mut *self.tx)
            .await
            .map_err(AppError::unexpected)?;
        }
        Ok(())
    }

    async fn album_ids_in_collection(
        &mut self,
        collection_id: i32,
        album_ids: &[i32],
    ) -> Result<HashSet<i32>, AppError> {
        let ids: Vec<i32> = sqlx::query_scalar(
            "SELECT album_id FROM collection_album WHERE collection_id = $1 AND album_id = ANY($2)",
        )
        .bind(collection_id)
        .bind(album_ids)
        .fetch_all(&mut *self.tx)
        .await
        .map_err(AppError::unexpected)?;
        Ok(ids.into_iter().collect())
    }

    async fn album_ids_in_other_collections(
        &mut self,
        user_id: i32,
        collection_id: i32,
        album_ids: &[i32],
    ) -> Result<HashSet<i32>, AppError> {
        let ids: Vec<i32> = sqlx::query_scalar(
            "SELECT DISTINCT ca.album_id FROM collection_album ca \
             JOIN collections c ON c.id = ca.collection_id \
             WHERE c.owner_id = $1 AND c.id <> $2 AND ca.album_id = ANY($3)",
        )
        .bind(user_id)
        .bind(collection_id)
        .bind(album_ids)
        .fetch_all(&mut *self.tx)
        .await
        .map_err(AppError::unexpected)?;
        Ok(ids.into_iter().collect())
    }

    async fn add_album_with_copies(
        &mut self,
        collection_id: i32,
        album_id: i32,
        copies: i32,
    ) -> Result<bool, AppError> {
        // A savepoint, as begin_nested: a row refused leaves the batch going
        let mut savepoint = (&mut self.tx).begin().await.map_err(AppError::unexpected)?;
        // Python stamps each album with its own datetime.now(): the latest added stays the last
        let added = sqlx::query(
            "WITH added AS (\
                INSERT INTO collection_album \
                    (collection_id, album_id, created_at, updated_at, pressing_confirmed) \
                VALUES ($1, $2, clock_timestamp(), clock_timestamp(), false) \
                RETURNING created_at) \
             INSERT INTO collection_album_copies (collection_id, album_id, created_at, updated_at) \
             SELECT $1, $2, created_at, created_at FROM added, generate_series(1, $3)",
        )
        .bind(collection_id)
        .bind(album_id)
        .bind(copies)
        .execute(&mut *savepoint)
        .await;
        match added {
            Ok(_) => {
                savepoint.commit().await.map_err(AppError::unexpected)?;
                Ok(true)
            }
            Err(sqlx::Error::Database(error)) if !matches!(error.kind(), ErrorKind::Other) => {
                savepoint.rollback().await.map_err(AppError::unexpected)?;
                Ok(false)
            }
            Err(error) => Err(AppError::unexpected(error)),
        }
    }

    async fn owned_album_ids(
        &mut self,
        user_id: i32,
        album_ids: &[i32],
    ) -> Result<HashSet<i32>, AppError> {
        let ids: Vec<i32> = sqlx::query_scalar(
            "SELECT DISTINCT ca.album_id FROM collection_album ca \
             JOIN collections c ON c.id = ca.collection_id \
             WHERE c.owner_id = $1 AND ca.album_id = ANY($2)",
        )
        .bind(user_id)
        .bind(album_ids)
        .fetch_all(&mut *self.tx)
        .await
        .map_err(AppError::unexpected)?;
        Ok(ids.into_iter().collect())
    }

    async fn wishlist_external_ids(
        &mut self,
        user_id: i32,
        source_id: i32,
        entity_type_id: i32,
        external_ids: &[String],
    ) -> Result<HashSet<String>, AppError> {
        let ids: Vec<String> = sqlx::query_scalar(
            "SELECT external_id FROM wishlist WHERE user_id = $1 AND external_source_id = $2 \
             AND entity_type_id = $3 AND external_id = ANY($4)",
        )
        .bind(user_id)
        .bind(source_id)
        .bind(entity_type_id)
        .bind(external_ids)
        .fetch_all(&mut *self.tx)
        .await
        .map_err(AppError::unexpected)?;
        Ok(ids.into_iter().collect())
    }

    async fn add_to_wishlist(&mut self, wish: &NewWish<'_>) -> Result<bool, AppError> {
        let done = sqlx::query(
            "INSERT INTO wishlist \
                (user_id, external_id, entity_type_id, external_source_id, title, image_url) \
             VALUES ($1, $2, $3, $4, $5, $6) \
             ON CONFLICT ON CONSTRAINT uq_wishlist_user_entity_source DO NOTHING",
        )
        .bind(wish.user_id)
        .bind(wish.external_id)
        .bind(wish.entity_type_id)
        .bind(wish.external_source_id)
        .bind(wish.title)
        .bind(wish.image_url)
        .execute(&mut *self.tx)
        .await
        .map_err(AppError::unexpected)?;
        Ok(done.rows_affected() > 0)
    }

    async fn delete_empty_collection(&mut self, collection_id: i32) -> Result<bool, AppError> {
        let done = sqlx::query(
            "DELETE FROM collections WHERE id = $1 \
             AND NOT EXISTS (SELECT 1 FROM collection_album WHERE collection_id = $1)",
        )
        .bind(collection_id)
        .execute(&mut *self.tx)
        .await
        .map_err(AppError::unexpected)?;
        Ok(done.rows_affected() > 0)
    }

    async fn save_job(&mut self, job: &ImportJob) -> Result<(), AppError> {
        save_job_query(job)
            .execute(&mut *self.tx)
            .await
            .map_err(AppError::unexpected)?;
        Ok(())
    }

    async fn commit(self) -> Result<(), AppError> {
        self.tx.commit().await.map_err(AppError::unexpected)
    }
}
