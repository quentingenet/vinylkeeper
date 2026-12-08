//! The export routes of app/endpoints/collections.py and external_references.py, with the log
//! lines of ExportService. They return a Response of their own, so FastAPI drops the CSRF cookie
//! the session sets: no cookie here either.

use std::future::Future;
use time::OffsetDateTime;

use axum::extract::State;
use axum::response::Response;

use vinylkeeper_application::error::AppError;
use vinylkeeper_domain::exports::{Export, ExportKind};

use crate::error::ApiError;
use crate::export::{FileFormat, download};
use crate::path::PathId;
use crate::session::CurrentMember;
use crate::state::AppState;

pub async fn collection_albums_csv(
    session: CurrentMember,
    PathId(collection_id): PathId,
    State(state): State<AppState>,
) -> Result<Response, ApiError> {
    let make = state
        .exports
        .collection_albums(session.member.id, collection_id);
    logged(
        &session,
        ExportKind::CollectionAlbums,
        Some(collection_id),
        FileFormat::Csv,
        make,
    )
    .await
}

pub async fn collection_artists_csv(
    session: CurrentMember,
    PathId(collection_id): PathId,
    State(state): State<AppState>,
) -> Result<Response, ApiError> {
    let make = state
        .exports
        .collection_artists(session.member.id, collection_id);
    logged(
        &session,
        ExportKind::CollectionArtists,
        Some(collection_id),
        FileFormat::Csv,
        make,
    )
    .await
}

pub async fn collection_albums_ods(
    session: CurrentMember,
    PathId(collection_id): PathId,
    State(state): State<AppState>,
) -> Result<Response, ApiError> {
    let make = state
        .exports
        .collection_albums(session.member.id, collection_id);
    logged(
        &session,
        ExportKind::CollectionAlbums,
        Some(collection_id),
        FileFormat::Ods,
        make,
    )
    .await
}

pub async fn collection_artists_ods(
    session: CurrentMember,
    PathId(collection_id): PathId,
    State(state): State<AppState>,
) -> Result<Response, ApiError> {
    let make = state
        .exports
        .collection_artists(session.member.id, collection_id);
    logged(
        &session,
        ExportKind::CollectionArtists,
        Some(collection_id),
        FileFormat::Ods,
        make,
    )
    .await
}

pub async fn wishlist_csv(
    session: CurrentMember,
    State(state): State<AppState>,
) -> Result<Response, ApiError> {
    let member = &session.member;
    let make = state.exports.wishlist(member.id, &member.username);
    logged(&session, ExportKind::Wishlist, None, FileFormat::Csv, make).await
}

pub async fn wishlist_ods(
    session: CurrentMember,
    State(state): State<AppState>,
) -> Result<Response, ApiError> {
    let member = &session.member;
    let make = state.exports.wishlist(member.id, &member.username);
    logged(&session, ExportKind::Wishlist, None, FileFormat::Ods, make).await
}

/// Makes the file between the "requested" line and the "success" or "failed" one
async fn logged(
    session: &CurrentMember,
    kind: ExportKind,
    collection_id: Option<i32>,
    format: FileFormat,
    make: impl Future<Output = Result<Export, AppError>>,
) -> Result<Response, ApiError> {
    let mut subject = format!(
        "kind={} format={} user={}",
        kind.name(),
        format.name(),
        session.member.username
    );
    if let Some(id) = collection_id {
        subject.push_str(&format!(" collection_id={id}"));
    }
    let made = async {
        let export = make.await?;
        let file = download(&export, format, OffsetDateTime::now_utc().date())
            .map_err(AppError::unexpected)?;
        Ok::<_, AppError>((export.rows.len(), file))
    };
    tracing::info!("Export requested: {subject}");
    match made.await {
        Ok((rows, file)) => {
            tracing::info!("Export success: {subject} rows={rows}");
            Ok(file)
        }
        Err(error) => {
            tracing::error!("Export failed: {subject} error={error}");
            Err(error.into())
        }
    }
}
