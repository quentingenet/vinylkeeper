//! The wishlist routes of app/endpoints/external_references.py

use axum::Json;
use axum::extract::State;
use axum::http::StatusCode;
use serde::Serialize;
use time::OffsetDateTime;
use uuid::Uuid;
use vinylkeeper_application::activity;
use vinylkeeper_application::collections::AddedOrder;
use vinylkeeper_application::wishlist::{AddedWish, WishlistQuery};
use vinylkeeper_domain::discogs::{DiscogsReference, EntityKind};
use vinylkeeper_domain::text::python_repr;
use vinylkeeper_domain::wishlist::{ShownWish, WishedPressing, WishlistCard};

use crate::body::MemberJson;
use crate::cookies::SetCookies;
use crate::error::ApiError;
use crate::json::serialize_datetime;
use crate::path::{PathId, PathInts, in_table};
use crate::query::QueryParams;
use crate::reference::ReferenceRequest;
use crate::routes::collections::PageResponse;
use crate::session::CurrentMember;
use crate::state::AppState;

/// `Query(None, max_length=255)` of the search, counted in characters
const SEARCH_MAX_CHARS: usize = 255;

/// WishlistPressingResponse
#[derive(Serialize)]
pub struct WishedPressingResponse {
    id: i32,
    external_id: String,
    title: String,
    image_url: Option<String>,
    #[serde(serialize_with = "serialize_datetime")]
    created_at: OffsetDateTime,
    release_year: Option<i16>,
    country: Option<String>,
    label: Option<String>,
    catno: Option<String>,
    formats: Vec<String>,
}

/// WishlistItemListResponse
#[derive(Serialize)]
pub struct WishlistCardResponse {
    id: i32,
    entity_type: String,
    external_id: String,
    title: String,
    image_url: Option<String>,
    #[serde(serialize_with = "serialize_datetime")]
    created_at: OffsetDateTime,
    pressings_count: i64,
    pressings: Vec<WishedPressingResponse>,
}

/// WishlistItemResponse
#[derive(Serialize)]
pub struct WishResponse {
    id: i32,
    external_id: String,
    title: String,
    image_url: String,
    #[serde(serialize_with = "serialize_datetime")]
    created_at: OffsetDateTime,
    entity_type: String,
    source: String,
}

/// AddToWishlistResponse
#[derive(Serialize)]
pub struct AddedWishResponse {
    item: WishResponse,
    is_new: bool,
    message: String,
    entity_type: &'static str,
}

impl AddedWishResponse {
    /// The message names the title sent, not the one stored
    fn new(added: AddedWish, reference: &DiscogsReference) -> Self {
        let kind = reference.kind.name();
        let title = &reference.title;
        let message = if added.is_new {
            format!("Added {kind} '{title}' to wishlist")
        } else {
            format!("Already have {kind} '{title}' in wishlist")
        };
        Self {
            item: added.wish.into(),
            is_new: added.is_new,
            message,
            entity_type: kind,
        }
    }
}

impl From<WishedPressing> for WishedPressingResponse {
    fn from(pressing: WishedPressing) -> Self {
        Self {
            id: pressing.id,
            external_id: pressing.external_id,
            title: pressing.title,
            image_url: pressing.image_url,
            created_at: pressing.created_at,
            release_year: pressing.release_year,
            country: pressing.country,
            label: pressing.label,
            catno: pressing.catno,
            formats: pressing.formats,
        }
    }
}

impl From<WishlistCard> for WishlistCardResponse {
    fn from(card: WishlistCard) -> Self {
        Self {
            id: card.id,
            entity_type: card.entity_type,
            external_id: card.external_id,
            title: card.title,
            image_url: card.image_url,
            created_at: card.created_at,
            pressings_count: card.pressings_count,
            pressings: card.pressings.into_iter().map(Into::into).collect(),
        }
    }
}

impl From<ShownWish> for WishResponse {
    fn from(wish: ShownWish) -> Self {
        Self {
            id: wish.id,
            external_id: wish.external_id,
            title: wish.title,
            image_url: wish.image_url,
            created_at: wish.created_at,
            entity_type: wish.entity_type,
            source: wish.source,
        }
    }
}

/// `page` above 0, `limit` from 1 to 50 (8 by default), `user_uuid` a UUID in any form the uuid
/// crate reads (pydantic-core reads it with the same crate), `search` up to 255 characters,
/// `sort_order` newest, oldest, artist or title exactly
fn wishlist_query(params: &QueryParams) -> Result<WishlistQuery, ApiError> {
    let page = params.int_within("page", 1, 1..=i64::MAX)?;
    let limit = params.int_within("limit", 8, 1..=50)?;
    let user_uuid = params
        .text("user_uuid")
        .map(|text| {
            Uuid::parse_str(text)
                .map(|uuid| uuid.hyphenated().to_string())
                .map_err(|_| ApiError::validation())
        })
        .transpose()?;
    let search = params.text("search");
    if search.is_some_and(|search| search.chars().count() > SEARCH_MAX_CHARS) {
        return Err(ApiError::validation());
    }
    let order = match params.text("sort_order") {
        None | Some("newest") => AddedOrder::Newest,
        Some("oldest") => AddedOrder::Oldest,
        Some("artist") => AddedOrder::Artist,
        Some("title") => AddedOrder::Title,
        Some(_) => return Err(ApiError::validation()),
    };
    Ok(WishlistQuery {
        user_uuid,
        search: search.map(str::to_owned),
        order,
        page,
        limit,
    })
}

/// The member's wishlist, or that of the member of `user_uuid`
pub async fn wishlist(
    session: CurrentMember,
    State(state): State<AppState>,
    params: QueryParams,
) -> Result<(SetCookies, Json<PageResponse<WishlistCardResponse>>), ApiError> {
    let query = wishlist_query(&params)?;
    let page = state.wishlist.page(session.member.id, query).await?;
    Ok((session.cookie, Json(page.into())))
}

pub async fn wish(
    session: CurrentMember,
    PathId(wish_id): PathId,
    State(state): State<AppState>,
) -> Result<(SetCookies, Json<WishResponse>), ApiError> {
    let wish = state.wishlist.wish(session.member.id, wish_id).await?;
    Ok((session.cookie, Json(wish.into())))
}

/// The Discogs enrichment of a new album comes with tranche 10: until then the nightly job
/// enriches it
pub async fn add_wish(
    State(state): State<AppState>,
    request: MemberJson<ReferenceRequest>,
) -> Result<(SetCookies, Json<AddedWishResponse>), ApiError> {
    let MemberJson { session, body } = request;
    let reference = DiscogsReference::from(body);
    let added = state.wishlist.add(session.member.id, &reference).await?;
    if added.is_new {
        activity!(
            session.member.username,
            "added {} {} to their wishlist",
            reference.kind.name(),
            python_repr(&reference.title)
        );
    }
    if reference.kind == EntityKind::Album {
        crate::background::enrich_album(&state, reference.external_id.clone());
    }
    Ok((
        session.cookie,
        Json(AddedWishResponse::new(added, &reference)),
    ))
}

/// A bare `int`: 0 or below is valid and matches nothing
pub async fn remove_wish(
    session: CurrentMember,
    PathInts([wish_id]): PathInts<1>,
    State(state): State<AppState>,
) -> Result<(SetCookies, StatusCode), ApiError> {
    state
        .wishlist
        .remove(session.member.id, in_table(wish_id)?)
        .await?;
    Ok((session.cookie, StatusCode::NO_CONTENT))
}
