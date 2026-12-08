//! The share link of a public collection, open to everyone (the shared routes of
//! app/endpoints/collections.py). No session is read. The answers are never kept: a collection
//! made private must stop showing at once.

use axum::Json;
use axum::extract::{FromRequestParts, Path, State};
use axum::http::header::CACHE_CONTROL;
use axum::http::request::Parts;
use serde::Serialize;
use vinylkeeper_application::shared::{SharedKind, SharedPage, SharedSummary};
use vinylkeeper_domain::collections::SharedItem;

use crate::error::ApiError;
use crate::query::QueryParams;
use crate::state::AppState;

type NoStore = [(axum::http::HeaderName, &'static str); 1];
const NO_STORE: NoStore = [(CACHE_CONTROL, "no-store")];

/// SharedCollectionResponse
#[derive(Serialize)]
pub struct SharedCollectionResponse {
    id: i32,
    name: String,
    description: Option<String>,
    owner_username: String,
    records_count: i64,
    artists_count: i64,
    wishlist_count: i64,
    likes_count: i64,
    cover_url: Option<String>,
}

/// SharedItem
#[derive(Serialize)]
pub struct SharedItemResponse {
    title: Option<String>,
    image_url: Option<String>,
}

/// SharedItemsResponse
#[derive(Serialize)]
pub struct SharedItemsResponse {
    items: Vec<SharedItemResponse>,
    total_count: i64,
    visible_count: i64,
    page: i64,
    total_pages: i64,
}

impl From<SharedSummary> for SharedCollectionResponse {
    fn from(summary: SharedSummary) -> Self {
        Self {
            id: summary.collection.id,
            name: summary.collection.name,
            description: summary.collection.description,
            owner_username: summary.collection.owner_username,
            records_count: summary.records_count,
            artists_count: summary.artists_count,
            wishlist_count: summary.wishlist_count,
            likes_count: summary.likes_count,
            cover_url: summary.cover_url,
        }
    }
}

impl From<SharedItem> for SharedItemResponse {
    fn from(item: SharedItem) -> Self {
        Self {
            title: item.title,
            image_url: item.image_url,
        }
    }
}

impl From<SharedPage> for SharedItemsResponse {
    fn from(page: SharedPage) -> Self {
        Self {
            items: page.items.into_iter().map(Into::into).collect(),
            total_count: page.total_count,
            visible_count: page.visible_count,
            page: page.page,
            total_pages: page.total_pages,
        }
    }
}

/// `Path(..., pattern="^[0-9a-f]{32}$")`: anything else is no link
fn is_share_token(text: &str) -> bool {
    text.len() == 32
        && text
            .bytes()
            .all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f'))
}

/// The path of a shared list: its token and its kind, both checked
pub struct SharedPath {
    token: String,
    kind: Option<SharedKind>,
}

impl<S: Send + Sync> FromRequestParts<S> for SharedPath {
    type Rejection = ApiError;

    async fn from_request_parts(parts: &mut Parts, state: &S) -> Result<Self, ApiError> {
        // Percent-decoded text that is not UTF-8 is refused by axum: it is no token either
        let Ok(Path(segments)) = Path::<Vec<String>>::from_request_parts(parts, state).await else {
            return Err(ApiError::validation());
        };
        let (token, kind) = match segments.as_slice() {
            [token] => (token, None),
            [token, kind] => (
                token,
                Some(SharedKind::parse(kind).ok_or_else(ApiError::validation)?),
            ),
            _ => return Err(ApiError::validation()),
        };
        if !is_share_token(token) {
            return Err(ApiError::validation());
        }
        Ok(Self {
            token: token.clone(),
            kind,
        })
    }
}

pub async fn summary(
    path: SharedPath,
    State(state): State<AppState>,
) -> Result<(NoStore, Json<SharedCollectionResponse>), ApiError> {
    let summary = state.shared.summary(&path.token).await?;
    Ok((NO_STORE, Json(summary.into())))
}

/// `page` from 1 to 10000
pub async fn items(
    path: SharedPath,
    State(state): State<AppState>,
    params: QueryParams,
) -> Result<(NoStore, Json<SharedItemsResponse>), ApiError> {
    let page = params.int_within("page", 1, 1..=10_000)?;
    let kind = path.kind.ok_or_else(ApiError::validation)?;
    let page = state.shared.items(&path.token, kind, page).await?;
    Ok((NO_STORE, Json(page.into())))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_token_is_32_lowercase_hex_digits() {
        assert!(is_share_token("c0000000000000000000000000000012"));
        for refused in [
            "C0000000000000000000000000000012",
            "c000000000000000000000000000012",
            "c00000000000000000000000000000120",
            "g0000000000000000000000000000012",
            "c000000000000000000000000000001\n",
        ] {
            assert!(!is_share_token(refused), "{refused}");
        }
    }
}
