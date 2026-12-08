//! The copies of an album in a collection, and the pressing its owner confirms (the copy routes
//! of app/endpoints/collections.py). Each answers the album with all its copies.

use axum::Json;
use axum::extract::State;
use axum::http::StatusCode;
use serde::Deserialize;
use serde_json::Value;
use vinylkeeper_application::collection_edits::CopyData;
use vinylkeeper_domain::records::VinylState;

use crate::body::MemberJson;
use crate::cookies::SetCookies;
use crate::error::ApiError;
use crate::fields::{field, sent};
use crate::path::PathInts;
use crate::routes::collections::CollectionAlbumResponse;
use crate::session::CurrentMember;
use crate::state::AppState;

/// CollectionAlbumCopyData: unknown keys are ignored
#[derive(Deserialize)]
pub struct CopyRequest {
    #[serde(default, deserialize_with = "sent_state")]
    state_record: Option<Option<VinylState>>,
    #[serde(default, deserialize_with = "sent_state")]
    state_cover: Option<Option<VinylState>>,
    #[serde(default, deserialize_with = "sent_month")]
    acquisition_month_year: Option<Option<String>>,
}

impl From<CopyRequest> for CopyData {
    fn from(request: CopyRequest) -> Self {
        Self {
            state_record: request.state_record,
            state_cover: request.state_cover,
            acquisition_month_year: request.acquisition_month_year,
        }
    }
}

/// A value of VinylStateEnum, as a string and exactly
pub(crate) fn state(value: Value) -> Result<VinylState, &'static str> {
    match &value {
        Value::String(name) => VinylState::parse(name).ok_or("not a state"),
        _ => Err("not a string"),
    }
}

/// YYYY-MM with a month from 01 to 12 and a year from 1900 to 2100. Only ASCII digits: Pydantic
/// would also take other decimal digits, which no client sends.
fn month(value: Value) -> Result<String, &'static str> {
    let Value::String(text) = value else {
        return Err("not a string");
    };
    let valid = match text.as_bytes() {
        [y1, y2, y3, y4, b'-', m1, m2]
            if [y1, y2, y3, y4, m1, m2].iter().all(|b| b.is_ascii_digit()) =>
        {
            let year: u32 = text[..4].parse().unwrap_or(0);
            let month: u32 = text[5..].parse().unwrap_or(0);
            (1900..=2100).contains(&year) && (1..=12).contains(&month)
        }
        _ => false,
    };
    if valid { Ok(text) } else { Err("not YYYY-MM") }
}

field!(sent_state -> Option<Option<VinylState>>, |value| sent(value, state));
field!(sent_month -> Option<Option<String>>, |value| sent(value, month));

/// The body is validated before the path, as FastAPI reports both together
pub async fn add_copy(
    State(state): State<AppState>,
    path: Result<PathInts<2>, ApiError>,
    request: MemberJson<CopyRequest>,
) -> Result<(StatusCode, SetCookies, Json<CollectionAlbumResponse>), ApiError> {
    let MemberJson { session, body } = request;
    let PathInts([collection_id, album_id]) = path?;
    let pressing = state
        .collection_edits
        .add_copy(session.member.id, collection_id, album_id, &body.into())
        .await?;
    Ok((StatusCode::CREATED, session.cookie, Json(pressing.into())))
}

pub async fn update_copy(
    State(state): State<AppState>,
    path: Result<PathInts<3>, ApiError>,
    request: MemberJson<CopyRequest>,
) -> Result<(SetCookies, Json<CollectionAlbumResponse>), ApiError> {
    let MemberJson { session, body } = request;
    let PathInts([collection_id, album_id, copy_id]) = path?;
    let pressing = state
        .collection_edits
        .update_copy(
            session.member.id,
            collection_id,
            album_id,
            copy_id,
            &body.into(),
        )
        .await?;
    Ok((session.cookie, Json(pressing.into())))
}

pub async fn delete_copy(
    session: CurrentMember,
    PathInts([collection_id, album_id, copy_id]): PathInts<3>,
    State(state): State<AppState>,
) -> Result<(SetCookies, Json<CollectionAlbumResponse>), ApiError> {
    let pressing = state
        .collection_edits
        .delete_copy(session.member.id, collection_id, album_id, copy_id)
        .await?;
    Ok((session.cookie, Json(pressing.into())))
}

/// No body is read: one sent is ignored, even broken
pub async fn confirm_pressing(
    session: CurrentMember,
    PathInts([collection_id, album_id]): PathInts<2>,
    State(state): State<AppState>,
) -> Result<(SetCookies, Json<CollectionAlbumResponse>), ApiError> {
    let pressing = state
        .collection_edits
        .confirm_pressing(session.member.id, collection_id, album_id)
        .await?;
    Ok((session.cookie, Json(pressing.into())))
}
