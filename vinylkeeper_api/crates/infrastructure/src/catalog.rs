//! The albums and artists that Discogs references point to, recorded on first use
//! (get_or_create_album and get_or_create_artist of the Python backend). Each helper runs in the
//! transaction of the write that needs the row.

use sqlx::{Postgres, Transaction};
use vinylkeeper_application::error::AppError;
use vinylkeeper_domain::discogs::{DiscogsReference, EntityKind, SOURCE};

/// The ids of the reference data a write needs: the source, and the kind when asked
pub(crate) async fn source_id(tx: &mut Transaction<'_, Postgres>) -> Result<i32, AppError> {
    let id: Option<i32> = sqlx::query_scalar("SELECT id FROM external_sources WHERE name = $1")
        .bind(SOURCE)
        .fetch_optional(&mut **tx)
        .await
        .map_err(AppError::unexpected)?;
    id.ok_or_else(|| missing(format!("external source {SOURCE}")))
}

pub(crate) async fn entity_type_id(
    tx: &mut Transaction<'_, Postgres>,
    kind: EntityKind,
) -> Result<i32, AppError> {
    let id: Option<i32> = sqlx::query_scalar("SELECT id FROM entity_types WHERE name = $1")
        .bind(kind.name())
        .fetch_optional(&mut **tx)
        .await
        .map_err(AppError::unexpected)?;
    id.ok_or_else(|| missing(format!("entity type {}", kind.name())))
}

fn missing(what: String) -> AppError {
    AppError::unexpected(std::io::Error::other(format!(
        "{what} missing from the reference data"
    )))
}

/// The id of the album or artist of the reference, created under its clean title with the cover
/// sent when it is not known yet. Looked up first, as in the Python backend: an insert that hits
/// the unique constraint would still use a value of the sequence. A concurrent creation of the
/// same one leaves a single row.
pub(crate) async fn ensure(
    tx: &mut Transaction<'_, Postgres>,
    reference: &DiscogsReference,
    source_id: i32,
) -> Result<i32, AppError> {
    let (select, insert) = match reference.kind {
        EntityKind::Album => (
            "SELECT id FROM albums WHERE external_album_id = $1 AND external_source_id = $2",
            "INSERT INTO albums (external_album_id, title, image_url, external_source_id) \
             VALUES ($1, $2, $3, $4) \
             ON CONFLICT ON CONSTRAINT uq_external_album_id_source DO NOTHING RETURNING id",
        ),
        EntityKind::Artist => (
            "SELECT id FROM artists WHERE external_artist_id = $1 AND external_source_id = $2",
            "INSERT INTO artists (external_artist_id, title, image_url, external_source_id) \
             VALUES ($1, $2, $3, $4) \
             ON CONFLICT ON CONSTRAINT uq_external_artist_id_source DO NOTHING RETURNING id",
        ),
    };
    let find = || {
        sqlx::query_scalar::<_, i32>(select)
            .bind(&reference.external_id)
            .bind(source_id)
    };
    if let Some(id) = find()
        .fetch_optional(&mut **tx)
        .await
        .map_err(AppError::unexpected)?
    {
        return Ok(id);
    }
    let created: Option<i32> = sqlx::query_scalar(insert)
        .bind(&reference.external_id)
        .bind(reference.clean_title())
        .bind(&reference.image_url)
        .bind(source_id)
        .fetch_optional(&mut **tx)
        .await
        .map_err(AppError::unexpected)?;
    match created {
        Some(id) => Ok(id),
        None => find()
            .fetch_one(&mut **tx)
            .await
            .map_err(AppError::unexpected),
    }
}
