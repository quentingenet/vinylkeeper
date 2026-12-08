//! The queries of app/repositories/spinning_now_repository.py. The scope ($2) limits them to some
//! collections of the member, all of them when empty.

use std::collections::HashMap;

use sqlx::{FromRow, PgPool};
use vinylkeeper_application::error::AppError;
use vinylkeeper_application::spinning_now::SpinningNowRepository;
use vinylkeeper_domain::spinning::{
    CollectionCount, CollectionRef, EraCount, LabelCount, MoodCount, SpinningAlbum, SpinningFilters,
};

use crate::works::work_key;

/// One album per work of the member, the first pressing standing for the work
macro_rules! member_albums {
    () => {
        concat!(
            "(SELECT DISTINCT ON (",
            work_key!(),
            ") ca.album_id ",
            "FROM collection_album ca JOIN collections c ON c.id = ca.collection_id ",
            "JOIN albums a ON a.id = ca.album_id ",
            "WHERE c.owner_id = $1 AND (cardinality($2::int4[]) = 0 OR c.id = ANY($2)) ",
            "ORDER BY ",
            work_key!(),
            ", ca.album_id) ua",
        )
    };
}

/// The year of the work, or of the pressing when Discogs knows no master year
macro_rules! year {
    () => {
        "coalesce(a.original_year, a.release_year)"
    };
}

/// The albums of the member matching the filters: moods $3, decades $4, genres $5
macro_rules! matching {
    () => {
        concat!(
            "FROM albums a JOIN ", member_albums!(), " ON ua.album_id = a.id ",
            "WHERE (cardinality($3::text[]) = 0 OR a.id IN (SELECT am.album_id FROM album_moods am ",
            "JOIN moods m ON m.id = am.mood_id WHERE m.name = ANY($3))) ",
            "AND (cardinality($4::int8[]) = 0 OR (", year!(), " IS NOT NULL ",
            "AND ", year!(), " / 10 * 10 = ANY($4))) ",
            "AND (cardinality($5::text[]) = 0 OR a.genres && $5)",
        )
    };
}

#[derive(Clone)]
pub struct PgSpinningNowRepository {
    pool: PgPool,
}

impl PgSpinningNowRepository {
    pub fn new(pool: PgPool) -> Self {
        Self { pool }
    }
}

#[derive(FromRow)]
struct AlbumRow {
    id: i32,
    external_album_id: String,
    external_master_id: Option<String>,
    title: Option<String>,
    artist_name: Option<String>,
    image_url: Option<String>,
    original_year: Option<i16>,
    release_year: Option<i16>,
    genres: Option<Vec<String>>,
    styles: Option<Vec<String>>,
}

impl SpinningNowRepository for PgSpinningNowRepository {
    async fn count_albums(&self, member_id: i32, scope: &[i32]) -> Result<i64, AppError> {
        sqlx::query_scalar(concat!("SELECT count(*) FROM ", member_albums!()))
            .bind(member_id)
            .bind(scope)
            .fetch_one(&self.pool)
            .await
            .map_err(AppError::unexpected)
    }

    async fn moods(&self, member_id: i32, scope: &[i32]) -> Result<Vec<MoodCount>, AppError> {
        let rows: Vec<(String, Option<String>, i64)> = sqlx::query_as(concat!(
            "SELECT m.name, m.description, count(*) FROM ",
            member_albums!(),
            " JOIN album_moods am ON am.album_id = ua.album_id JOIN moods m ON m.id = am.mood_id ",
            "GROUP BY m.name, m.description ORDER BY count(*) DESC, m.name",
        ))
        .bind(member_id)
        .bind(scope)
        .fetch_all(&self.pool)
        .await
        .map_err(AppError::unexpected)?;
        Ok(rows
            .into_iter()
            .map(|(name, description, count)| MoodCount {
                name,
                description,
                count,
            })
            .collect())
    }

    async fn eras(&self, member_id: i32, scope: &[i32]) -> Result<Vec<EraCount>, AppError> {
        let rows: Vec<(i32, i64)> = sqlx::query_as(concat!(
            "SELECT ",
            year!(),
            " / 10 * 10 AS decade, count(*) FROM ",
            member_albums!(),
            " JOIN albums a ON a.id = ua.album_id WHERE ",
            year!(),
            " IS NOT NULL ",
            "GROUP BY decade ORDER BY decade",
        ))
        .bind(member_id)
        .bind(scope)
        .fetch_all(&self.pool)
        .await
        .map_err(AppError::unexpected)?;
        Ok(rows
            .into_iter()
            .map(|(decade, count)| EraCount { decade, count })
            .collect())
    }

    async fn genres(&self, member_id: i32, scope: &[i32]) -> Result<Vec<LabelCount>, AppError> {
        let rows: Vec<(String, i64)> = sqlx::query_as(concat!(
            "SELECT genre.value, count(*) FROM ",
            member_albums!(),
            " JOIN albums a ON a.id = ua.album_id ",
            "JOIN unnest(a.genres) AS genre(value) ON genre.value IS NOT NULL ",
            "GROUP BY genre.value ORDER BY count(*) DESC, genre.value",
        ))
        .bind(member_id)
        .bind(scope)
        .fetch_all(&self.pool)
        .await
        .map_err(AppError::unexpected)?;
        Ok(rows
            .into_iter()
            .map(|(label, count)| LabelCount { label, count })
            .collect())
    }

    async fn collections(&self, member_id: i32) -> Result<Vec<CollectionCount>, AppError> {
        let rows: Vec<(i32, String, i64)> = sqlx::query_as(concat!(
            "SELECT c.id, c.name, count(DISTINCT ", work_key!(), ") FROM collections c ",
            "JOIN collection_album ca ON ca.collection_id = c.id JOIN albums a ON a.id = ca.album_id ",
            "WHERE c.owner_id = $1 GROUP BY c.id, c.name ORDER BY c.name",
        ))
        .bind(member_id)
        .fetch_all(&self.pool)
        .await
        .map_err(AppError::unexpected)?;
        Ok(rows
            .into_iter()
            .map(|(id, name, count)| CollectionCount { id, name, count })
            .collect())
    }

    async fn count_matching(
        &self,
        member_id: i32,
        filters: &SpinningFilters,
    ) -> Result<i64, AppError> {
        sqlx::query_scalar(concat!("SELECT count(*) ", matching!()))
            .bind(member_id)
            .bind(scope_of(filters))
            .bind(&filters.moods)
            .bind(&filters.decades)
            .bind(&filters.genres)
            .fetch_one(&self.pool)
            .await
            .map_err(AppError::unexpected)
    }

    async fn pick(
        &self,
        member_id: i32,
        filters: &SpinningFilters,
        limit: i64,
    ) -> Result<Vec<SpinningAlbum>, AppError> {
        let rows: Vec<AlbumRow> = sqlx::query_as(concat!(
            "SELECT a.id, a.external_album_id, a.external_master_id, a.title, a.artist_name, ",
            "a.image_url, a.original_year, a.release_year, a.genres, a.styles ",
            matching!(),
            " ORDER BY random() LIMIT $6",
        ))
        .bind(member_id)
        .bind(scope_of(filters))
        .bind(&filters.moods)
        .bind(&filters.decades)
        .bind(&filters.genres)
        .bind(limit)
        .fetch_all(&self.pool)
        .await
        .map_err(AppError::unexpected)?;
        let ids: Vec<i32> = rows.iter().map(|row| row.id).collect();
        let mut moods = self.moods_by_album(&ids).await?;
        let mut collections = self.collections_by_album(member_id, &ids).await?;
        Ok(rows
            .into_iter()
            .map(|row| SpinningAlbum {
                moods: moods.remove(&row.id).unwrap_or_default(),
                collections: collections.remove(&row.id).unwrap_or_default(),
                id: row.id,
                external_album_id: row.external_album_id,
                external_master_id: row.external_master_id,
                title: row.title,
                artist_name: row.artist_name,
                image_url: row.image_url,
                original_year: row.original_year,
                release_year: row.release_year,
                genres: row.genres,
                styles: row.styles,
            })
            .collect())
    }
}

impl PgSpinningNowRepository {
    async fn moods_by_album(&self, ids: &[i32]) -> Result<HashMap<i32, Vec<String>>, AppError> {
        let rows: Vec<(i32, String)> = sqlx::query_as(concat!(
            "SELECT am.album_id, m.name FROM album_moods am JOIN moods m ON m.id = am.mood_id ",
            "WHERE am.album_id = ANY($1) ORDER BY am.album_id, m.name",
        ))
        .bind(ids)
        .fetch_all(&self.pool)
        .await
        .map_err(AppError::unexpected)?;
        let mut moods: HashMap<i32, Vec<String>> = HashMap::new();
        for (album_id, name) in rows {
            moods.entry(album_id).or_default().push(name);
        }
        Ok(moods)
    }

    /// The member's own collections holding each album or another pressing of its work
    async fn collections_by_album(
        &self,
        member_id: i32,
        ids: &[i32],
    ) -> Result<HashMap<i32, Vec<CollectionRef>>, AppError> {
        let rows: Vec<(i32, i32, String)> = sqlx::query_as(concat!(
            "SELECT DISTINCT p.id, c.id, c.name FROM albums p ",
            "JOIN albums a ON ",
            work_key!(),
            " = coalesce(p.external_master_id, 'release:' || p.id::text) ",
            "JOIN collection_album ca ON ca.album_id = a.id ",
            "JOIN collections c ON c.id = ca.collection_id ",
            "WHERE c.owner_id = $1 AND p.id = ANY($2) ORDER BY p.id, c.name, c.id",
        ))
        .bind(member_id)
        .bind(ids)
        .fetch_all(&self.pool)
        .await
        .map_err(AppError::unexpected)?;
        let mut collections: HashMap<i32, Vec<CollectionRef>> = HashMap::new();
        for (album_id, id, name) in rows {
            collections
                .entry(album_id)
                .or_default()
                .push(CollectionRef { id, name });
        }
        Ok(collections)
    }
}

/// The collections of the filters, already checked to fit in int4
fn scope_of(filters: &SpinningFilters) -> Vec<i32> {
    filters
        .collection_ids
        .iter()
        .filter_map(|id| i32::try_from(*id).ok())
        .collect()
}
