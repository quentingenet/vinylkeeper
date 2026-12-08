//! Writes of the collections table (app/repositories/collection_repository.py)

use sqlx::error::ErrorKind;
use sqlx::{PgPool, Postgres, Transaction};
use time::OffsetDateTime;
use vinylkeeper_application::collection_edits::{
    CollectionEditRepository, CopyData, NewCollection, SaveLinks, StoredChanges,
};
use vinylkeeper_application::error::AppError;
use vinylkeeper_domain::discogs::DiscogsReference;
use vinylkeeper_domain::records::{Pressing, VinylState, is_numeric_external_id};

use crate::catalog;
use crate::collections::PgCollectionRepository;

#[derive(Clone)]
pub struct PgCollectionEditRepository {
    pool: PgPool,
    /// Reads an album back as the responses show it
    collections: PgCollectionRepository,
}

impl PgCollectionEditRepository {
    pub fn new(pool: PgPool) -> Self {
        Self {
            collections: PgCollectionRepository::new(pool.clone()),
            pool,
        }
    }
}

/// The album of the collection, in the statements on its copies
macro_rules! touch_album {
    () => {
        "UPDATE collection_album SET updated_at = now() WHERE collection_id = $1 AND album_id = $2"
    };
}

impl CollectionEditRepository for PgCollectionEditRepository {
    async fn owner_and_name(&self, collection_id: i32) -> Result<Option<(i32, String)>, AppError> {
        sqlx::query_as("SELECT owner_id, name FROM collections WHERE id = $1")
            .bind(collection_id)
            .fetch_optional(&self.pool)
            .await
            .map_err(AppError::unexpected)
    }

    async fn named(&self, owner_id: i32, name: &str) -> Result<Option<i32>, AppError> {
        sqlx::query_scalar("SELECT id FROM collections WHERE owner_id = $1 AND name = $2")
            .bind(owner_id)
            .bind(name)
            .fetch_optional(&self.pool)
            .await
            .map_err(AppError::unexpected)
    }

    async fn create(
        &self,
        owner_id: i32,
        collection: &NewCollection,
        mood_id: Option<i32>,
    ) -> Result<i32, AppError> {
        let mut tx = self.pool.begin().await.map_err(AppError::unexpected)?;
        // The share token comes from the default of the column
        let inserted = sqlx::query_scalar(
            "INSERT INTO collections (name, description, is_public, mood_id, owner_id) \
             VALUES ($1, $2, $3, $4, $5) RETURNING id",
        )
        .bind(&collection.name)
        .bind(&collection.description)
        .bind(collection.is_public)
        .bind(mood_id)
        .bind(owner_id)
        .fetch_one(&mut *tx)
        .await;
        let id: i32 = match inserted {
            Ok(id) => id,
            Err(sqlx::Error::Database(error)) if !matches!(error.kind(), ErrorKind::Other) => {
                tracing::error!("Database integrity error creating collection: {error}");
                return Err(AppError::Duplicate {
                    field: "name",
                    value: collection.name.clone(),
                });
            }
            Err(error) => return Err(AppError::unexpected(error)),
        };
        let album_ids = table_ids(&collection.album_ids)?;
        let artist_ids = table_ids(&collection.artist_ids)?;
        add_records(&mut tx, id, &album_ids, &artist_ids).await?;
        refuse_unshowable(&mut tx, id).await?;
        tx.commit().await.map_err(AppError::unexpected)?;
        Ok(id)
    }

    async fn save_links(&self, collection_id: i32) -> Result<SaveLinks, AppError> {
        let (saved_from, save_id, save_name): (Option<i32>, Option<i32>, Option<String>) =
            sqlx::query_as(
                "SELECT c.saved_from_collection_id, s.id, s.name FROM collections c \
                 LEFT JOIN collections s ON s.saved_from_collection_id = c.id \
                 WHERE c.id = $1",
            )
            .bind(collection_id)
            .fetch_one(&self.pool)
            .await
            .map_err(AppError::unexpected)?;
        Ok(SaveLinks {
            saved_from,
            save: save_id.zip(save_name),
        })
    }

    async fn paris_today(&self) -> Result<String, AppError> {
        sqlx::query_scalar("SELECT (now() AT TIME ZONE 'Europe/Paris')::date::text")
            .fetch_one(&self.pool)
            .await
            .map_err(AppError::unexpected)
    }

    async fn names_starting_with(
        &self,
        owner_id: i32,
        prefix: &str,
    ) -> Result<Vec<String>, AppError> {
        sqlx::query_scalar(
            "SELECT name FROM collections WHERE owner_id = $1 AND starts_with(name, $2)",
        )
        .bind(owner_id)
        .bind(prefix)
        .fetch_all(&self.pool)
        .await
        .map_err(AppError::unexpected)
    }

    async fn save_copy(&self, source_id: i32, name: &str) -> Result<i32, AppError> {
        let mut tx = self.pool.begin().await.map_err(AppError::unexpected)?;
        let id = save_copy(&mut tx, source_id, name).await?;
        tx.commit().await.map_err(AppError::unexpected)?;
        Ok(id)
    }

    async fn delete(&self, collection_id: i32) -> Result<(), AppError> {
        sqlx::query("DELETE FROM collections WHERE id = $1")
            .bind(collection_id)
            .execute(&self.pool)
            .await
            .map_err(AppError::unexpected)?;
        Ok(())
    }

    async fn remove_album(&self, collection_id: i32, album_id: i32) -> Result<bool, AppError> {
        let removed =
            sqlx::query("DELETE FROM collection_album WHERE collection_id = $1 AND album_id = $2")
                .bind(collection_id)
                .bind(album_id)
                .execute(&self.pool)
                .await
                .map_err(AppError::unexpected)?;
        Ok(removed.rows_affected() > 0)
    }

    async fn remove_artist(&self, collection_id: i32, artist_id: i32) -> Result<(), AppError> {
        sqlx::query("DELETE FROM collection_artist WHERE collection_id = $1 AND artist_id = $2")
            .bind(collection_id)
            .bind(artist_id)
            .execute(&self.pool)
            .await
            .map_err(AppError::unexpected)?;
        Ok(())
    }

    async fn copy_ids(
        &self,
        collection_id: i32,
        album_id: i32,
    ) -> Result<Option<Vec<i32>>, AppError> {
        sqlx::query_scalar(
            "SELECT array_remove(array_agg(cc.id ORDER BY cc.id), NULL) \
             FROM collection_album ca LEFT JOIN collection_album_copies cc \
                ON cc.collection_id = ca.collection_id AND cc.album_id = ca.album_id \
             WHERE ca.collection_id = $1 AND ca.album_id = $2 GROUP BY ca.album_id",
        )
        .bind(collection_id)
        .bind(album_id)
        .fetch_optional(&self.pool)
        .await
        .map_err(AppError::unexpected)
    }

    async fn pressing(
        &self,
        collection_id: i32,
        album_id: i32,
    ) -> Result<Option<Pressing>, AppError> {
        self.collections.pressing(collection_id, album_id).await
    }

    async fn add_copy(
        &self,
        collection_id: i32,
        album_id: i32,
        data: &CopyData,
    ) -> Result<(), AppError> {
        sqlx::query(concat!(
            "WITH added AS (INSERT INTO collection_album_copies \
                (collection_id, album_id, state_record, state_cover, acquisition_month_year, \
                 created_at, updated_at) \
             VALUES ($1, $2, $3, $4, $5, now(), now())) ",
            touch_album!()
        ))
        .bind(collection_id)
        .bind(album_id)
        .bind(state_id(data.state_record.flatten()))
        .bind(state_id(data.state_cover.flatten()))
        .bind(data.acquisition_month_year.clone().flatten())
        .execute(&self.pool)
        .await
        .map_err(AppError::unexpected)?;
        Ok(())
    }

    async fn update_copy(
        &self,
        collection_id: i32,
        album_id: i32,
        copy_id: i32,
        data: &CopyData,
    ) -> Result<(), AppError> {
        sqlx::query(concat!(
            "WITH edited AS (UPDATE collection_album_copies SET \
                state_record = CASE WHEN $4 THEN $5 ELSE state_record END, \
                state_cover = CASE WHEN $6 THEN $7 ELSE state_cover END, \
                acquisition_month_year = CASE WHEN $8 THEN $9 ELSE acquisition_month_year END, \
                updated_at = now() \
             WHERE id = $3 AND collection_id = $1 AND album_id = $2) ",
            touch_album!()
        ))
        .bind(collection_id)
        .bind(album_id)
        .bind(copy_id)
        .bind(data.state_record.is_some())
        .bind(state_id(data.state_record.flatten()))
        .bind(data.state_cover.is_some())
        .bind(state_id(data.state_cover.flatten()))
        .bind(data.acquisition_month_year.is_some())
        .bind(data.acquisition_month_year.clone().flatten())
        .execute(&self.pool)
        .await
        .map_err(AppError::unexpected)?;
        Ok(())
    }

    async fn delete_copy(
        &self,
        collection_id: i32,
        album_id: i32,
        copy_id: i32,
    ) -> Result<(), AppError> {
        sqlx::query(concat!(
            "WITH deleted AS (DELETE FROM collection_album_copies \
             WHERE id = $3 AND collection_id = $1 AND album_id = $2) ",
            touch_album!()
        ))
        .bind(collection_id)
        .bind(album_id)
        .bind(copy_id)
        .execute(&self.pool)
        .await
        .map_err(AppError::unexpected)?;
        Ok(())
    }

    async fn confirm_pressing(&self, collection_id: i32, album_id: i32) -> Result<(), AppError> {
        sqlx::query(
            "UPDATE collection_album SET pressing_confirmed = true, updated_at = now() \
             WHERE collection_id = $1 AND album_id = $2",
        )
        .bind(collection_id)
        .bind(album_id)
        .execute(&self.pool)
        .await
        .map_err(AppError::unexpected)?;
        Ok(())
    }

    async fn replace_album(
        &self,
        collection_id: i32,
        album_id: i32,
        reference: &DiscogsReference,
    ) -> Result<Option<i32>, AppError> {
        let mut tx = self.pool.begin().await.map_err(AppError::unexpected)?;
        let source_id = catalog::source_id(&mut tx).await?;
        // Recorded before the album is looked up, as in Python: a refusal rolls it back
        let release = catalog::ensure(&mut tx, reference, source_id).await?;
        let row_of = |album: i32| {
            sqlx::query_scalar::<_, Option<OffsetDateTime>>(
                "SELECT created_at FROM collection_album \
                 WHERE collection_id = $1 AND album_id = $2 FOR UPDATE",
            )
            .bind(collection_id)
            .bind(album)
        };
        let Some(added_at) = row_of(album_id)
            .fetch_optional(&mut *tx)
            .await
            .map_err(AppError::unexpected)?
        else {
            return Ok(None);
        };
        if release == album_id {
            sqlx::query(
                "UPDATE collection_album SET pressing_confirmed = true, updated_at = now() \
                 WHERE collection_id = $1 AND album_id = $2",
            )
            .bind(collection_id)
            .bind(album_id)
            .execute(&mut *tx)
            .await
            .map_err(AppError::unexpected)?;
        } else {
            let present = row_of(release)
                .fetch_optional(&mut *tx)
                .await
                .map_err(AppError::unexpected)?
                .is_some();
            // The earliest known addition date of both; least() leaves NULLs out
            let target = if present {
                "UPDATE collection_album SET created_at = least(created_at, $3), \
                    updated_at = now(), pressing_confirmed = true \
                 WHERE collection_id = $1 AND album_id = $2"
            } else {
                "INSERT INTO collection_album \
                    (collection_id, album_id, created_at, updated_at, pressing_confirmed) \
                 VALUES ($1, $2, $3, now(), true)"
            };
            sqlx::query(target)
                .bind(collection_id)
                .bind(release)
                .bind(added_at)
                .execute(&mut *tx)
                .await
                .map_err(AppError::unexpected)?;
            // The copies first: they reference the row of the album
            sqlx::query(
                "UPDATE collection_album_copies SET album_id = $3 \
                 WHERE collection_id = $1 AND album_id = $2",
            )
            .bind(collection_id)
            .bind(album_id)
            .bind(release)
            .execute(&mut *tx)
            .await
            .map_err(AppError::unexpected)?;
            sqlx::query("DELETE FROM collection_album WHERE collection_id = $1 AND album_id = $2")
                .bind(collection_id)
                .bind(album_id)
                .execute(&mut *tx)
                .await
                .map_err(AppError::unexpected)?;
        }
        tx.commit().await.map_err(AppError::unexpected)?;
        Ok(Some(release))
    }

    async fn update(&self, collection_id: i32, changes: &StoredChanges) -> Result<(), AppError> {
        // Each key sent is written; the row is left alone when none of them changes it
        sqlx::query(
            "UPDATE collections SET \
                name = CASE WHEN $2 THEN $3 ELSE name END, \
                description = CASE WHEN $4 THEN $5 ELSE description END, \
                is_public = CASE WHEN $6 THEN $7 ELSE is_public END, \
                mood_id = CASE WHEN $8 THEN $9 ELSE mood_id END, \
                updated_at = now() \
             WHERE id = $1 AND (($2 AND name IS DISTINCT FROM $3) \
                OR ($4 AND description IS DISTINCT FROM $5) \
                OR ($6 AND is_public IS DISTINCT FROM $7) \
                OR ($8 AND mood_id IS DISTINCT FROM $9))",
        )
        .bind(collection_id)
        .bind(changes.name.is_some())
        .bind(&changes.name)
        .bind(changes.description.is_some())
        .bind(changes.description.clone().flatten())
        .bind(changes.is_public.is_some())
        .bind(changes.is_public.flatten())
        .bind(changes.mood_id.is_some())
        .bind(changes.mood_id.flatten())
        .execute(&self.pool)
        .await
        .map_err(|error| {
            // Python logs the integrity error, then fails on the broken session: a bare 500
            if let sqlx::Error::Database(refused) = &error
                && !matches!(refused.kind(), ErrorKind::Other)
            {
                tracing::error!("Database integrity error updating collection: {refused}");
            }
            AppError::unexpected(error)
        })?;
        Ok(())
    }
}

/// A private copy of the collection with its records, copies and artists, in the transaction
/// of the caller (save_collection_copy)
pub(crate) async fn save_copy(
    tx: &mut Transaction<'_, Postgres>,
    source_id: i32,
    name: &str,
) -> Result<i32, AppError> {
    let inserted = sqlx::query_scalar(
        "INSERT INTO collections \
             (name, description, is_public, owner_id, mood_id, saved_from_collection_id) \
         SELECT $2, description, false, owner_id, mood_id, id FROM collections \
         WHERE id = $1 RETURNING id",
    )
    .bind(source_id)
    .bind(name)
    .fetch_one(&mut **tx)
    .await;
    let id: i32 = match inserted {
        Ok(id) => id,
        Err(sqlx::Error::Database(error)) if !matches!(error.kind(), ErrorKind::Other) => {
            tracing::error!("Database integrity error creating collection: {error}");
            return Err(AppError::Duplicate {
                field: "name",
                value: name.to_owned(),
            });
        }
        Err(error) => return Err(AppError::unexpected(error)),
    };
    // One INSERT ... SELECT per table, whatever the size of the collection
    let statements: [&'static str; 3] = [
        "INSERT INTO collection_album \
             (collection_id, album_id, pressing_confirmed, created_at, updated_at) \
         SELECT $2, album_id, pressing_confirmed, created_at, updated_at \
         FROM collection_album WHERE collection_id = $1 ORDER BY album_id",
        "INSERT INTO collection_album_copies \
             (collection_id, album_id, state_record, state_cover, acquisition_month_year, \
              created_at, updated_at) \
         SELECT $2, album_id, state_record, state_cover, acquisition_month_year, \
                created_at, updated_at \
         FROM collection_album_copies WHERE collection_id = $1 ORDER BY id",
        "INSERT INTO collection_artist (collection_id, artist_id, created_at, updated_at) \
         SELECT $2, artist_id, created_at, updated_at \
         FROM collection_artist WHERE collection_id = $1 ORDER BY artist_id",
    ];
    for statement in statements {
        sqlx::query(statement)
            .bind(source_id)
            .bind(id)
            .execute(&mut **tx)
            .await
            .map_err(AppError::unexpected)?;
    }
    Ok(id)
}

fn state_id(state: Option<VinylState>) -> Option<i32> {
    state.map(VinylState::id)
}

/// asyncpg refuses an id beyond the integer columns: a bare 500
fn table_ids(ids: &[i64]) -> Result<Vec<i32>, AppError> {
    ids.iter()
        .map(|&id| i32::try_from(id).map_err(AppError::unexpected))
        .collect()
}

/// The albums that exist, each with its first copy, and the artists that exist
async fn add_records(
    tx: &mut Transaction<'_, Postgres>,
    collection_id: i32,
    album_ids: &[i32],
    artist_ids: &[i32],
) -> Result<(), AppError> {
    if !album_ids.is_empty() {
        // Python stamps each album with its own datetime.now(), in the order of the ids: one
        // microsecond apart here, so that the latest added stays the last id
        sqlx::query(
            "WITH found AS (\
                SELECT id, now() + (row_number() OVER (ORDER BY id) - 1) \
                    * interval '1 microsecond' AS added_at \
                FROM albums WHERE id = ANY($2)), \
             added AS (\
                INSERT INTO collection_album \
                    (collection_id, album_id, created_at, updated_at, pressing_confirmed) \
                SELECT $1, id, added_at, added_at, false FROM found \
                RETURNING album_id, created_at) \
             INSERT INTO collection_album_copies (collection_id, album_id, created_at, updated_at) \
             SELECT $1, album_id, created_at, created_at FROM added ORDER BY album_id",
        )
        .bind(collection_id)
        .bind(album_ids)
        .execute(&mut **tx)
        .await
        .map_err(AppError::unexpected)?;
    }
    if !artist_ids.is_empty() {
        sqlx::query(
            "INSERT INTO collection_artist (collection_id, artist_id, created_at, updated_at) \
             SELECT $1, id, now(), now() FROM artists WHERE id = ANY($2)",
        )
        .bind(collection_id)
        .bind(artist_ids)
        .execute(&mut **tx)
        .await
        .map_err(AppError::unexpected)?;
    }
    Ok(())
}

/// The response schema refuses an album whose Discogs id is not numeric, or an artist without
/// title
async fn refuse_unshowable(
    tx: &mut Transaction<'_, Postgres>,
    collection_id: i32,
) -> Result<(), AppError> {
    let external_ids: Vec<String> = sqlx::query_scalar(
        "SELECT a.external_album_id FROM collection_album ca \
         JOIN albums a ON a.id = ca.album_id WHERE ca.collection_id = $1",
    )
    .bind(collection_id)
    .fetch_all(&mut **tx)
    .await
    .map_err(AppError::unexpected)?;
    if let Some(id) = external_ids.iter().find(|id| !is_numeric_external_id(id)) {
        return Err(refused(format!("album with external id {id:?}")));
    }
    let untitled: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM collection_artist cr JOIN artists ar ON ar.id = cr.artist_id \
         WHERE cr.collection_id = $1 AND ar.title IS NULL)",
    )
    .bind(collection_id)
    .fetch_one(&mut **tx)
    .await
    .map_err(AppError::unexpected)?;
    if untitled {
        return Err(refused("artist without title".to_owned()));
    }
    Ok(())
}

fn refused(reason: String) -> AppError {
    AppError::unexpected(std::io::Error::other(format!(
        "response validation failed: {reason}"
    )))
}
