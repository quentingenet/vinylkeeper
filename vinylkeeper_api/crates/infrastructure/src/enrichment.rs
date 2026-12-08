//! The Discogs enrichment of albums and their rule moods, with the queries of
//! app/repositories/album_enrichment_repository.py and mood_assignment_repository.py. Each write
//! is committed at once, as Python commits after each step.

use std::collections::HashMap;

use sqlx::PgPool;
use time::OffsetDateTime;
use vinylkeeper_application::enrichment::{AlbumTags, EnrichmentRepository, ReleaseValues};
use vinylkeeper_application::enrichment_job::{
    EditionUpdate, EnrichmentBacklog, Identity, PendingAlbum,
};
use vinylkeeper_application::error::AppError;
use vinylkeeper_domain::moods::MoodRules;

#[derive(Clone)]
pub struct PgEnrichmentRepository {
    pool: PgPool,
}

impl PgEnrichmentRepository {
    pub fn new(pool: PgPool) -> Self {
        Self { pool }
    }
}

/// SmallInteger columns: a year is within 1000 and 2999
fn small(year: Option<i32>) -> Option<i16> {
    year.and_then(|year| i16::try_from(year).ok())
}

impl EnrichmentRepository for PgEnrichmentRepository {
    async fn pending_release(&self, external_album_id: &str) -> Result<Option<i32>, AppError> {
        sqlx::query_scalar(concat!(
            "SELECT a.id FROM albums a JOIN external_sources s ON s.id = a.external_source_id ",
            "WHERE s.name = 'discogs' AND a.external_album_id = $1 AND a.enriched_at IS NULL ",
            "LIMIT 1",
        ))
        .bind(external_album_id)
        .fetch_optional(&self.pool)
        .await
        .map_err(AppError::unexpected)
    }

    async fn save_release(&self, album_id: i32, release: &ReleaseValues) -> Result<(), AppError> {
        // Title and cover only when Discogs gives them: a sparse payload keeps the current ones
        sqlx::query(concat!(
            "UPDATE albums SET title = coalesce($2, title), image_url = coalesce($3, image_url), ",
            "external_master_id = $4, release_year = $5, artist_name = $6, genres = $7, ",
            "styles = $8, original_year = $9, enrichment_status = $10, country = $11, ",
            "label = $12, catno = $13, formats = $14, enriched_at = now(), updated_at = now() ",
            "WHERE id = $1",
        ))
        .bind(album_id)
        .bind(&release.title)
        .bind(&release.image_url)
        .bind(&release.external_master_id)
        .bind(small(release.release_year))
        .bind(&release.artist_name)
        .bind(&release.genres)
        .bind(&release.styles)
        .bind(small(release.original_year))
        .bind(release.status)
        .bind(&release.edition.country)
        .bind(&release.edition.label)
        .bind(&release.edition.catno)
        .bind(&release.edition.formats)
        .execute(&self.pool)
        .await
        .map_err(AppError::unexpected)?;
        Ok(())
    }

    async fn mark_not_found(&self, album_id: i32) -> Result<(), AppError> {
        sqlx::query(concat!(
            "UPDATE albums SET enrichment_status = 'not_found', enriched_at = now(), ",
            "updated_at = now() WHERE id = $1",
        ))
        .bind(album_id)
        .execute(&self.pool)
        .await
        .map_err(AppError::unexpected)?;
        Ok(())
    }

    async fn pending_master(&self, album_id: i32) -> Result<Option<String>, AppError> {
        let master: Option<Option<String>> = sqlx::query_scalar(
            "SELECT external_master_id FROM albums WHERE id = $1 AND enrichment_status = 'pending_master'",
        )
        .bind(album_id)
        .fetch_optional(&self.pool)
        .await
        .map_err(AppError::unexpected)?;
        Ok(master.flatten())
    }

    async fn known_original_year(&self, external_master_id: &str) -> Result<Option<i32>, AppError> {
        let year: Option<i16> = sqlx::query_scalar(concat!(
            "SELECT original_year FROM albums WHERE external_master_id = $1 ",
            "AND enrichment_status = 'ok' AND original_year IS NOT NULL LIMIT 1",
        ))
        .bind(external_master_id)
        .fetch_optional(&self.pool)
        .await
        .map_err(AppError::unexpected)?;
        Ok(year.map(i32::from))
    }

    async fn save_master_year(
        &self,
        external_master_id: &str,
        original_year: Option<i32>,
    ) -> Result<u64, AppError> {
        let done = sqlx::query(concat!(
            "UPDATE albums SET original_year = $2, enrichment_status = 'ok', updated_at = now() ",
            "WHERE external_master_id = $1 AND enrichment_status = 'pending_master'",
        ))
        .bind(external_master_id)
        .bind(small(original_year))
        .execute(&self.pool)
        .await
        .map_err(AppError::unexpected)?;
        Ok(done.rows_affected())
    }

    async fn mood_rules(&self) -> Result<MoodRules, AppError> {
        let rows: Vec<(String, String, i16)> = sqlx::query_as(
            "SELECT r.tag, m.name, r.weight FROM tag_mood_rules r JOIN moods m ON m.id = r.mood_id",
        )
        .fetch_all(&self.pool)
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

    async fn mood_ids(&self) -> Result<HashMap<String, i32>, AppError> {
        let rows: Vec<(String, i32)> = sqlx::query_as("SELECT name, id FROM moods")
            .fetch_all(&self.pool)
            .await
            .map_err(AppError::unexpected)?;
        Ok(rows.into_iter().collect())
    }

    async fn enriched_tags(&self, album_id: i32) -> Result<Option<AlbumTags>, AppError> {
        let row: Option<(Vec<String>, Vec<String>)> = sqlx::query_as(concat!(
            "SELECT coalesce(styles, '{}'), coalesce(genres, '{}') FROM albums WHERE id = $1 ",
            "AND enrichment_status IN ('ok', 'pending_master')",
        ))
        .bind(album_id)
        .fetch_optional(&self.pool)
        .await
        .map_err(AppError::unexpected)?;
        Ok(row.map(|(styles, genres)| AlbumTags { styles, genres }))
    }

    async fn has_curated_moods(&self, album_id: i32) -> Result<bool, AppError> {
        sqlx::query_scalar(concat!(
            "SELECT EXISTS (SELECT 1 FROM album_moods WHERE album_id = $1 ",
            "AND source IN ('llm', 'user'))",
        ))
        .bind(album_id)
        .fetch_one(&self.pool)
        .await
        .map_err(AppError::unexpected)
    }

    async fn replace_rule_moods(&self, album_id: i32, mood_ids: &[i32]) -> Result<(), AppError> {
        let mut tx = self.pool.begin().await.map_err(AppError::unexpected)?;
        sqlx::query("DELETE FROM album_moods WHERE album_id = $1 AND source = 'rule'")
            .bind(album_id)
            .execute(&mut *tx)
            .await
            .map_err(AppError::unexpected)?;
        sqlx::query(concat!(
            "INSERT INTO album_moods (album_id, mood_id, source) ",
            "SELECT $1, mood_id, 'rule' FROM unnest($2::int4[]) AS mood_id",
        ))
        .bind(album_id)
        .bind(mood_ids)
        .execute(&mut *tx)
        .await
        .map_err(AppError::unexpected)?;
        tx.commit().await.map_err(AppError::unexpected)
    }
}

/// The Discogs albums kept by the filter, in the order of Python. LIMIT NULL is no limit.
macro_rules! discogs_albums {
    ($($filter:expr),+) => {
        concat!(
            "SELECT a.id, a.external_album_id FROM albums a ",
            "JOIN external_sources s ON s.id = a.external_source_id WHERE s.name = 'discogs' AND ",
            $($filter,)+
            " ORDER BY a.id LIMIT $1"
        )
    };
}

/// Enriched, and not gone from Discogs
macro_rules! enriched {
    () => {
        "a.enriched_at IS NOT NULL AND a.enrichment_status <> 'not_found' AND "
    };
}

impl PgEnrichmentRepository {
    async fn albums(
        &self,
        sql: &'static str,
        before: Option<OffsetDateTime>,
        limit: Option<i64>,
    ) -> Result<Vec<PendingAlbum>, AppError> {
        let mut query = sqlx::query_as::<_, (i32, String)>(sql).bind(limit);
        if let Some(before) = before {
            query = query.bind(before);
        }
        query
            .fetch_all(&self.pool)
            .await
            .map_err(AppError::unexpected)
    }
}

impl EnrichmentBacklog for PgEnrichmentRepository {
    async fn pending_releases(&self, limit: Option<i64>) -> Result<Vec<PendingAlbum>, AppError> {
        self.albums(discogs_albums!("a.enriched_at IS NULL"), None, limit)
            .await
    }

    async fn pending_masters(&self, limit: Option<i64>) -> Result<Vec<String>, AppError> {
        sqlx::query_scalar(concat!(
            "SELECT external_master_id FROM albums WHERE enrichment_status = 'pending_master' ",
            "AND external_master_id IS NOT NULL GROUP BY external_master_id ",
            "ORDER BY external_master_id LIMIT $1",
        ))
        .bind(limit)
        .fetch_all(&self.pool)
        .await
        .map_err(AppError::unexpected)
    }

    async fn pending_editions(&self, limit: Option<i64>) -> Result<Vec<PendingAlbum>, AppError> {
        let sql = discogs_albums!(enriched!(), "a.formats IS NULL");
        self.albums(sql, None, limit).await
    }

    async fn stale_editions(
        &self,
        before: OffsetDateTime,
        limit: Option<i64>,
    ) -> Result<Vec<PendingAlbum>, AppError> {
        let sql = discogs_albums!(enriched!(), "a.formats IS NOT NULL AND a.updated_at < $2");
        self.albums(sql, Some(before), limit).await
    }

    async fn stale_titles(&self, limit: Option<i64>) -> Result<Vec<PendingAlbum>, AppError> {
        let sql = discogs_albums!(
            enriched!(),
            "a.artist_name IS NOT NULL AND ",
            "left(a.title, length(a.artist_name) + 3) <> a.artist_name || ' - '"
        );
        self.albums(sql, None, limit).await
    }

    async fn save_edition(&self, album_id: i32, update: &EditionUpdate) -> Result<(), AppError> {
        let query = match update {
            EditionUpdate::Fetched(edition) => sqlx::query(concat!(
                "UPDATE albums SET country = $2, label = $3, catno = $4, formats = $5, ",
                "updated_at = now() WHERE id = $1",
            ))
            .bind(album_id)
            .bind(&edition.country)
            .bind(&edition.label)
            .bind(&edition.catno)
            .bind(&edition.formats),
            EditionUpdate::Closed => {
                sqlx::query("UPDATE albums SET formats = '{}', updated_at = now() WHERE id = $1")
                    .bind(album_id)
            }
            EditionUpdate::Touched => {
                sqlx::query("UPDATE albums SET updated_at = now() WHERE id = $1").bind(album_id)
            }
        };
        query
            .execute(&self.pool)
            .await
            .map_err(AppError::unexpected)?;
        Ok(())
    }

    async fn save_identity(&self, album_id: i32, identity: &Identity) -> Result<(), AppError> {
        sqlx::query(concat!(
            "UPDATE albums SET title = coalesce($2, title), image_url = coalesce($3, image_url), ",
            "artist_name = coalesce($4, artist_name) WHERE id = $1",
        ))
        .bind(album_id)
        .bind(&identity.title)
        .bind(&identity.image_url)
        .bind(&identity.artist_name)
        .execute(&self.pool)
        .await
        .map_err(AppError::unexpected)?;
        Ok(())
    }
}
