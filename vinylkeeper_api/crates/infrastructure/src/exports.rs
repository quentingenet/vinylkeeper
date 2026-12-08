//! The rows of the exports, with the queries of CollectionAlbumRepository.get_collection_albums,
//! CollectionRepository.get_collection_artists and WishlistRepository.get_user_wishlist_all

use std::collections::HashMap;

use sqlx::{FromRow, PgPool};
use time::OffsetDateTime;
use vinylkeeper_application::collections::CollectionHead;
use vinylkeeper_application::error::AppError;
use vinylkeeper_application::exports::ExportRepository;
use vinylkeeper_domain::exports::{ExportedAlbum, ExportedArtist, ExportedCopy, ExportedWish};

use crate::collections;

#[derive(Clone)]
pub struct PgExportRepository {
    pool: PgPool,
}

impl PgExportRepository {
    pub fn new(pool: PgPool) -> Self {
        Self { pool }
    }
}

#[derive(FromRow)]
struct AlbumRow {
    album_id: i32,
    external_album_id: Option<String>,
    source: Option<String>,
    title: Option<String>,
    image_url: Option<String>,
    release_year: Option<i16>,
    country: Option<String>,
    label: Option<String>,
    catno: Option<String>,
    formats: Option<Vec<String>>,
    external_master_id: Option<String>,
    pressing_confirmed: bool,
    added_at: Option<OffsetDateTime>,
    updated_at: Option<OffsetDateTime>,
}

#[derive(FromRow)]
struct CopyRow {
    album_id: i32,
    state_record: Option<i32>,
    state_cover: Option<i32>,
    acquisition_month_year: Option<String>,
}

#[derive(FromRow)]
struct ArtistRow {
    artist_id: i32,
    external_artist_id: Option<String>,
    source: Option<String>,
    title: Option<String>,
    image_url: Option<String>,
    added_at: Option<OffsetDateTime>,
    updated_at: Option<OffsetDateTime>,
}

#[derive(FromRow)]
struct WishRow {
    wish_id: i32,
    entity_type: Option<String>,
    external_id: Option<String>,
    source: Option<String>,
    title: Option<String>,
    image_url: Option<String>,
    added_at: Option<OffsetDateTime>,
}

impl ExportRepository for PgExportRepository {
    async fn collection(&self, collection_id: i32) -> Result<Option<CollectionHead>, AppError> {
        collections::head(&self.pool, collection_id).await
    }

    async fn albums(&self, collection_id: i32) -> Result<Vec<ExportedAlbum>, AppError> {
        let rows: Vec<AlbumRow> = sqlx::query_as(concat!(
            "SELECT a.id AS album_id, a.external_album_id, s.name AS source, a.title, a.image_url, ",
            "a.release_year, a.country, a.label, a.catno, a.formats, a.external_master_id, ",
            "ca.pressing_confirmed, ca.created_at AS added_at, ca.updated_at ",
            "FROM albums a JOIN collection_album ca ON ca.album_id = a.id ",
            "LEFT JOIN external_sources s ON s.id = a.external_source_id ",
            "WHERE ca.collection_id = $1 ORDER BY lower(a.title), ca.created_at, a.id",
        ))
        .bind(collection_id)
        .fetch_all(&self.pool)
        .await
        .map_err(AppError::unexpected)?;
        let copy_rows: Vec<CopyRow> = sqlx::query_as(concat!(
            "SELECT album_id, state_record, state_cover, acquisition_month_year ",
            "FROM collection_album_copies WHERE collection_id = $1 ORDER BY id",
        ))
        .bind(collection_id)
        .fetch_all(&self.pool)
        .await
        .map_err(AppError::unexpected)?;
        let mut copies: HashMap<i32, Vec<ExportedCopy>> = HashMap::new();
        for copy in copy_rows {
            copies.entry(copy.album_id).or_default().push(ExportedCopy {
                state_record: copy.state_record,
                state_cover: copy.state_cover,
                acquisition_month_year: copy.acquisition_month_year,
            });
        }
        Ok(rows
            .into_iter()
            .map(|row| ExportedAlbum {
                copies: copies.remove(&row.album_id).unwrap_or_default(),
                album_id: row.album_id,
                external_album_id: row.external_album_id,
                source: row.source,
                title: row.title,
                image_url: row.image_url,
                release_year: row.release_year,
                country: row.country,
                label: row.label,
                catno: row.catno,
                formats: row.formats,
                external_master_id: row.external_master_id,
                pressing_confirmed: row.pressing_confirmed,
                added_at: row.added_at,
                updated_at: row.updated_at,
            })
            .collect())
    }

    async fn artists(&self, collection_id: i32) -> Result<Vec<ExportedArtist>, AppError> {
        let rows: Vec<ArtistRow> = sqlx::query_as(concat!(
            "SELECT ar.id AS artist_id, ar.external_artist_id, s.name AS source, ar.title, ",
            "ar.image_url, cr.created_at AS added_at, cr.updated_at ",
            "FROM artists ar JOIN collection_artist cr ON cr.artist_id = ar.id ",
            "LEFT JOIN external_sources s ON s.id = ar.external_source_id ",
            "WHERE cr.collection_id = $1 ORDER BY cr.created_at DESC NULLS LAST",
        ))
        .bind(collection_id)
        .fetch_all(&self.pool)
        .await
        .map_err(AppError::unexpected)?;
        Ok(rows
            .into_iter()
            .map(|row| ExportedArtist {
                artist_id: row.artist_id,
                external_artist_id: row.external_artist_id,
                source: row.source,
                title: row.title,
                image_url: row.image_url,
                added_at: row.added_at,
                updated_at: row.updated_at,
            })
            .collect())
    }

    async fn wishes(&self, member_id: i32) -> Result<Vec<ExportedWish>, AppError> {
        let rows: Vec<WishRow> = sqlx::query_as(concat!(
            "SELECT w.id AS wish_id, et.name AS entity_type, w.external_id, s.name AS source, ",
            "w.title, w.image_url, w.created_at AS added_at ",
            "FROM wishlist w LEFT JOIN entity_types et ON et.id = w.entity_type_id ",
            "LEFT JOIN external_sources s ON s.id = w.external_source_id ",
            "WHERE w.user_id = $1 ORDER BY w.created_at DESC",
        ))
        .bind(member_id)
        .fetch_all(&self.pool)
        .await
        .map_err(AppError::unexpected)?;
        Ok(rows
            .into_iter()
            .map(|row| ExportedWish {
                wish_id: row.wish_id,
                entity_type: row.entity_type,
                external_id: row.external_id,
                source: row.source,
                title: row.title,
                image_url: row.image_url,
                added_at: row.added_at,
            })
            .collect())
    }
}
