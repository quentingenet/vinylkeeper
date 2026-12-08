//! Discogs records added to collections, with the queries of
//! app/repositories/external_reference_repository.py and CollectionAlbumRepository.add_or_update

use sqlx::{PgPool, Postgres, Transaction};
use time::OffsetDateTime;
use vinylkeeper_application::collection_edits::CopyData;
use vinylkeeper_application::collections::CollectionHead;
use vinylkeeper_application::error::AppError;
use vinylkeeper_application::external_references::{
    AlbumChoices, CollectedArtist, ExternalReferenceRepository, WishToMove,
};
use vinylkeeper_domain::discogs::{DiscogsReference, EntityKind, SOURCE};
use vinylkeeper_domain::records::{OwnedPressing, VinylState};

use crate::{catalog, collections};

#[derive(Clone)]
pub struct PgExternalReferenceRepository {
    pool: PgPool,
}

impl PgExternalReferenceRepository {
    pub fn new(pool: PgPool) -> Self {
        Self { pool }
    }
}

#[derive(sqlx::FromRow)]
struct OwnedRow {
    collection_id: i32,
    collection_name: String,
    album_id: i32,
    external_album_id: String,
    title: Option<String>,
    same_release: bool,
    pressing_confirmed: bool,
    copies_count: i64,
    release_year: Option<i16>,
    country: Option<String>,
    label: Option<String>,
    catno: Option<String>,
    formats: Vec<String>,
}

impl From<OwnedRow> for OwnedPressing {
    fn from(row: OwnedRow) -> Self {
        Self {
            collection_id: row.collection_id,
            collection_name: row.collection_name,
            album_id: row.album_id,
            external_album_id: row.external_album_id,
            title: row.title,
            same_release: row.same_release,
            pressing_confirmed: row.pressing_confirmed,
            copies_count: row.copies_count,
            release_year: row.release_year,
            country: row.country,
            label: row.label,
            catno: row.catno,
            formats: row.formats,
        }
    }
}

impl ExternalReferenceRepository for PgExternalReferenceRepository {
    async fn collection(&self, collection_id: i32) -> Result<Option<CollectionHead>, AppError> {
        collections::head(&self.pool, collection_id).await
    }

    async fn add_album(
        &self,
        collection_id: i32,
        reference: &DiscogsReference,
        choices: &AlbumChoices,
    ) -> Result<bool, AppError> {
        let mut tx = self.pool.begin().await.map_err(AppError::unexpected)?;
        let source_id = catalog::source_id(&mut tx).await?;
        let album_id = catalog::ensure(&mut tx, reference, source_id).await?;
        let added = put_album(&mut tx, collection_id, album_id, choices).await?;
        tx.commit().await.map_err(AppError::unexpected)?;
        Ok(added)
    }

    async fn add_artist(
        &self,
        collection_id: i32,
        reference: &DiscogsReference,
    ) -> Result<CollectedArtist, AppError> {
        let mut tx = self.pool.begin().await.map_err(AppError::unexpected)?;
        let source_id = catalog::source_id(&mut tx).await?;
        let artist_id = catalog::ensure(&mut tx, reference, source_id).await?;
        let kept: Option<OffsetDateTime> = sqlx::query_scalar(
            "UPDATE collection_artist SET updated_at = now(), \
                created_at = coalesce(created_at, now()) \
             WHERE collection_id = $1 AND artist_id = $2 RETURNING created_at",
        )
        .bind(collection_id)
        .bind(artist_id)
        .fetch_optional(&mut *tx)
        .await
        .map_err(AppError::unexpected)?;
        let (added_at, is_new) = match kept {
            Some(added_at) => (added_at, false),
            None => {
                let added_at = sqlx::query_scalar(
                    "INSERT INTO collection_artist \
                        (collection_id, artist_id, created_at, updated_at) \
                     VALUES ($1, $2, now(), now()) RETURNING created_at",
                )
                .bind(collection_id)
                .bind(artist_id)
                .fetch_one(&mut *tx)
                .await
                .map_err(AppError::unexpected)?;
                (added_at, true)
            }
        };
        tx.commit().await.map_err(AppError::unexpected)?;
        Ok(CollectedArtist {
            artist_id,
            added_at,
            is_new,
        })
    }

    async fn wish(&self, wish_id: i32) -> Result<Option<WishToMove>, AppError> {
        type Row = (i32, i32, String, String, String, String);
        let row: Option<Row> = sqlx::query_as(
            "SELECT w.user_id, w.external_source_id, et.name, w.external_id, \
                    coalesce(w.title, ''), coalesce(w.image_url, '') \
             FROM wishlist w JOIN entity_types et ON et.id = w.entity_type_id \
             WHERE w.id = $1",
        )
        .bind(wish_id)
        .fetch_optional(&self.pool)
        .await
        .map_err(AppError::unexpected)?;
        let Some((owner_id, source_id, kind, external_id, title, image_url)) = row else {
            return Ok(None);
        };
        // entity_types holds album and artist only
        let kind = EntityKind::parse(&kind).ok_or_else(|| {
            AppError::unexpected(std::io::Error::other(format!("unknown entity type {kind}")))
        })?;
        Ok(Some(WishToMove {
            owner_id,
            source_id,
            reference: DiscogsReference {
                external_id,
                kind,
                title,
                image_url,
            },
        }))
    }

    async fn move_wish(
        &self,
        wish_id: i32,
        wish: &WishToMove,
        collection_id: i32,
        pressing_confirmed: bool,
    ) -> Result<bool, AppError> {
        let mut tx = self.pool.begin().await.map_err(AppError::unexpected)?;
        let entity_id = catalog::ensure(&mut tx, &wish.reference, wish.source_id).await?;
        let added = match wish.reference.kind {
            EntityKind::Album => {
                let choices = AlbumChoices {
                    condition: CopyData::default(),
                    pressing_confirmed,
                    add_copy: true,
                };
                put_album(&mut tx, collection_id, entity_id, &choices).await?
            }
            EntityKind::Artist => {
                let inserted = sqlx::query(
                    "INSERT INTO collection_artist \
                        (collection_id, artist_id, created_at, updated_at) \
                     SELECT $1, $2, now(), now() WHERE NOT EXISTS (\
                        SELECT 1 FROM collection_artist WHERE collection_id = $1 AND artist_id = $2)",
                )
                .bind(collection_id)
                .bind(entity_id)
                .execute(&mut *tx)
                .await
                .map_err(AppError::unexpected)?;
                inserted.rows_affected() > 0
            }
        };
        sqlx::query("DELETE FROM wishlist WHERE id = $1")
            .bind(wish_id)
            .execute(&mut *tx)
            .await
            .map_err(AppError::unexpected)?;
        tx.commit().await.map_err(AppError::unexpected)?;
        Ok(added)
    }

    async fn owned_pressings(
        &self,
        member_id: i32,
        external_id: &str,
        master_id: Option<&str>,
    ) -> Result<Vec<OwnedPressing>, AppError> {
        let rows: Vec<OwnedRow> = sqlx::query_as(
            "SELECT ca.collection_id, c.name AS collection_name, a.id AS album_id, \
                    a.external_album_id, a.title, a.external_album_id = $2 AS same_release, \
                    ca.pressing_confirmed, \
                    (SELECT count(*) FROM collection_album_copies cc \
                     WHERE cc.collection_id = ca.collection_id AND cc.album_id = ca.album_id) \
                        AS copies_count, \
                    a.release_year, a.country, a.label, a.catno, \
                    coalesce(a.formats, '{}') AS formats \
             FROM collection_album ca \
             JOIN albums a ON a.id = ca.album_id \
             JOIN collections c ON c.id = ca.collection_id \
             WHERE c.owner_id = $1 \
               AND a.external_source_id = (SELECT id FROM external_sources WHERE name = $4) \
               AND (a.external_album_id = $2 OR a.external_master_id = $3) \
             ORDER BY c.name, ca.created_at",
        )
        .bind(member_id)
        .bind(external_id)
        .bind(master_id)
        .bind(SOURCE)
        .fetch_all(&self.pool)
        .await
        .map_err(AppError::unexpected)?;
        Ok(rows.into_iter().map(Into::into).collect())
    }
}

/// The rules of CollectionAlbumRepository.add_or_update: a new album comes with its first copy;
/// one already there gets another copy when asked, otherwise the condition goes to its first
/// copy. The first addition date stays and a confirmed pressing never goes back. True when the
/// album came into the collection.
async fn put_album(
    tx: &mut Transaction<'_, Postgres>,
    collection_id: i32,
    album_id: i32,
    choices: &AlbumChoices,
) -> Result<bool, AppError> {
    let present: Option<i32> = sqlx::query_scalar(
        "SELECT 1 FROM collection_album WHERE collection_id = $1 AND album_id = $2 FOR UPDATE",
    )
    .bind(collection_id)
    .bind(album_id)
    .fetch_optional(&mut **tx)
    .await
    .map_err(AppError::unexpected)?;
    let condition = &choices.condition;
    if present.is_none() {
        sqlx::query(
            "INSERT INTO collection_album \
                (collection_id, album_id, created_at, updated_at, pressing_confirmed) \
             VALUES ($1, $2, now(), now(), $3)",
        )
        .bind(collection_id)
        .bind(album_id)
        .bind(choices.pressing_confirmed)
        .execute(&mut **tx)
        .await
        .map_err(AppError::unexpected)?;
        insert_copy(tx, collection_id, album_id, condition).await?;
        return Ok(true);
    }
    if choices.add_copy {
        insert_copy(tx, collection_id, album_id, condition).await?;
    } else if *condition != CopyData::default() {
        update_first_copy(tx, collection_id, album_id, condition).await?;
    }
    sqlx::query(
        "UPDATE collection_album SET pressing_confirmed = pressing_confirmed OR $3, \
            updated_at = now(), created_at = coalesce(created_at, now()) \
         WHERE collection_id = $1 AND album_id = $2",
    )
    .bind(collection_id)
    .bind(album_id)
    .bind(choices.pressing_confirmed)
    .execute(&mut **tx)
    .await
    .map_err(AppError::unexpected)?;
    Ok(false)
}

fn state_id(state: Option<Option<VinylState>>) -> Option<i32> {
    state.flatten().map(VinylState::id)
}

/// A new copy, with the condition sent and nothing for the rest
async fn insert_copy(
    tx: &mut Transaction<'_, Postgres>,
    collection_id: i32,
    album_id: i32,
    condition: &CopyData,
) -> Result<(), AppError> {
    sqlx::query(
        "INSERT INTO collection_album_copies \
            (collection_id, album_id, state_record, state_cover, acquisition_month_year, \
             created_at, updated_at) \
         VALUES ($1, $2, $3, $4, $5, now(), now())",
    )
    .bind(collection_id)
    .bind(album_id)
    .bind(state_id(condition.state_record))
    .bind(state_id(condition.state_cover))
    .bind(condition.acquisition_month_year.clone().flatten())
    .execute(&mut **tx)
    .await
    .map_err(AppError::unexpected)?;
    Ok(())
}

/// The condition sent on the oldest copy, created when the album has none left
async fn update_first_copy(
    tx: &mut Transaction<'_, Postgres>,
    collection_id: i32,
    album_id: i32,
    condition: &CopyData,
) -> Result<(), AppError> {
    let first: Option<i32> = sqlx::query_scalar(
        "SELECT id FROM collection_album_copies \
         WHERE collection_id = $1 AND album_id = $2 ORDER BY id LIMIT 1",
    )
    .bind(collection_id)
    .bind(album_id)
    .fetch_optional(&mut **tx)
    .await
    .map_err(AppError::unexpected)?;
    let Some(copy_id) = first else {
        return insert_copy(tx, collection_id, album_id, condition).await;
    };
    sqlx::query(
        "UPDATE collection_album_copies SET \
            state_record = CASE WHEN $2 THEN $3 ELSE state_record END, \
            state_cover = CASE WHEN $4 THEN $5 ELSE state_cover END, \
            acquisition_month_year = CASE WHEN $6 THEN $7 ELSE acquisition_month_year END, \
            updated_at = now() \
         WHERE id = $1",
    )
    .bind(copy_id)
    .bind(condition.state_record.is_some())
    .bind(state_id(condition.state_record))
    .bind(condition.state_cover.is_some())
    .bind(state_id(condition.state_cover))
    .bind(condition.acquisition_month_year.is_some())
    .bind(condition.acquisition_month_year.clone().flatten())
    .execute(&mut **tx)
    .await
    .map_err(AppError::unexpected)?;
    Ok(())
}
