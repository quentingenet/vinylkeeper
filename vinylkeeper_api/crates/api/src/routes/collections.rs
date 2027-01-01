//! Reading collections (the read routes of app/endpoints/collections.py, schemas of
//! app/schemas/collection_schema.py)

use axum::Json;
use axum::extract::State;
use serde::Serialize;
use time::OffsetDateTime;
use vinylkeeper_application::collections::{
    AddedOrder, CardPage, Page, PublicOrder, SearchResults,
};
use vinylkeeper_domain::collections::{CollectionCard, CollectionDetails, Owner};
use vinylkeeper_domain::records::{AlbumCopy, CollectionArtist, ExternalSource, Pressing, Record};

use crate::cookies::SetCookies;
use crate::error::ApiError;
use crate::json::serialize_datetime;
use crate::path::PathId;
use crate::query::QueryParams;
use crate::session::CurrentMember;
use crate::state::AppState;

/// UserMiniResponse
#[derive(Serialize)]
pub struct OwnerResponse {
    username: String,
    user_uuid: String,
}

/// CollectionDetailResponse. The owner is shown by user_uuid, twice as in Python.
#[derive(Serialize)]
pub struct CollectionDetailResponse {
    id: i32,
    name: String,
    description: Option<String>,
    is_public: bool,
    share_token: String,
    mood_id: Option<i32>,
    owner_uuid: String,
    owner: OwnerResponse,
    likes_count: i64,
    is_liked_by_user: bool,
    #[serde(serialize_with = "serialize_datetime")]
    created_at: OffsetDateTime,
    #[serde(serialize_with = "serialize_datetime")]
    updated_at: OffsetDateTime,
}

/// CollectionListItemResponse
#[derive(Serialize)]
pub struct CollectionListItemResponse {
    id: i32,
    name: String,
    description: Option<String>,
    is_public: bool,
    mood_id: Option<i32>,
    share_token: String,
    owner: OwnerResponse,
    likes_count: i64,
    is_liked_by_user: bool,
    albums_count: i64,
    artists_count: i64,
    #[serde(serialize_with = "serialize_datetime")]
    created_at: OffsetDateTime,
    #[serde(serialize_with = "serialize_datetime")]
    updated_at: OffsetDateTime,
    preview_images: Vec<String>,
    saved_from_collection_id: Option<i32>,
    save_collection_id: Option<i32>,
    save_collection_name: Option<String>,
}

/// PaginatedCollectionListResponse
#[derive(Serialize)]
pub struct PaginatedCollectionListResponse {
    items: Vec<CollectionListItemResponse>,
    total: i64,
    page: i64,
    limit: i64,
    total_pages: i64,
}

impl From<CollectionCard> for CollectionListItemResponse {
    fn from(card: CollectionCard) -> Self {
        let (save_collection_id, save_collection_name) = card.save.unzip();
        Self {
            id: card.id,
            name: card.name,
            description: card.description,
            is_public: card.is_public,
            mood_id: card.mood_id,
            share_token: card.share_token,
            owner: card.owner.into(),
            likes_count: card.likes_count,
            is_liked_by_user: card.is_liked,
            albums_count: card.albums_count,
            artists_count: card.artists_count,
            created_at: card.created_at,
            updated_at: card.updated_at,
            preview_images: card.preview_images,
            saved_from_collection_id: card.saved_from_collection_id,
            save_collection_id,
            save_collection_name,
        }
    }
}

impl From<CardPage> for PaginatedCollectionListResponse {
    fn from(page: CardPage) -> Self {
        Self {
            items: page.items.into_iter().map(Into::into).collect(),
            total: page.total,
            page: page.page,
            limit: page.limit,
            total_pages: page.total_pages,
        }
    }
}

/// The external_source dict of the album responses
#[derive(Serialize)]
pub struct ExternalSourceResponse {
    id: i32,
    name: String,
}

/// CollectionAlbumCopyResponse
#[derive(Serialize)]
pub struct AlbumCopyResponse {
    id: i32,
    state_record: Option<&'static str>,
    state_cover: Option<&'static str>,
    acquisition_month_year: Option<String>,
    #[serde(serialize_with = "serialize_datetime")]
    created_at: OffsetDateTime,
    #[serde(serialize_with = "serialize_datetime")]
    updated_at: OffsetDateTime,
}

/// CollectionAlbumResponse: the fields of AlbumBase first, as Pydantic orders inherited fields.
/// The two counts are never filled on these routes.
#[derive(Serialize)]
pub struct CollectionAlbumResponse {
    external_album_id: String,
    external_source_id: i32,
    external_source: ExternalSourceResponse,
    title: Option<String>,
    image_url: Option<String>,
    id: i32,
    #[serde(serialize_with = "serialize_datetime")]
    created_at: OffsetDateTime,
    #[serde(serialize_with = "serialize_datetime")]
    updated_at: OffsetDateTime,
    collections_count: i64,
    wishlist_count: i64,
    copies: Vec<AlbumCopyResponse>,
    copies_count: usize,
    external_master_id: Option<String>,
    pressing_confirmed: bool,
    release_year: Option<i16>,
    country: Option<String>,
    label: Option<String>,
    catno: Option<String>,
    formats: Vec<String>,
}

/// CollectionRecordResponse
#[derive(Serialize)]
pub struct CollectionRecordResponse {
    work_key: String,
    title: Option<String>,
    image_url: Option<String>,
    pressings: Vec<CollectionAlbumResponse>,
    pressings_count: usize,
    copies_count: usize,
    #[serde(serialize_with = "serialize_datetime")]
    created_at: OffsetDateTime,
    #[serde(serialize_with = "serialize_datetime")]
    updated_at: OffsetDateTime,
}

/// CollectionArtistResponse. The service has refused an artist without title.
#[derive(Serialize)]
pub struct CollectionArtistResponse {
    id: i32,
    external_artist_id: String,
    title: Option<String>,
    image_url: Option<String>,
    external_source: ExternalSourceResponse,
    #[serde(serialize_with = "serialize_datetime")]
    created_at: OffsetDateTime,
    #[serde(serialize_with = "serialize_datetime")]
    updated_at: OffsetDateTime,
    collections_count: i64,
}

/// CollectionSearchResponse: the query and the search type as sent
#[derive(Serialize)]
pub struct CollectionSearchResponse {
    albums: Vec<CollectionAlbumResponse>,
    artists: Vec<CollectionArtistResponse>,
    query: String,
    search_type: String,
}

/// LikeStatusResponse. last_liked_at is never filled, as in the Python backend.
#[derive(Serialize)]
pub struct LikeStatusResponse {
    collection_id: i32,
    liked: bool,
    likes_count: i64,
    last_liked_at: Option<()>,
}

/// PaginatedRecordsResponse, and the other paginated lists of a collection
#[derive(Serialize)]
pub struct PageResponse<T> {
    items: Vec<T>,
    total: i64,
    page: i64,
    limit: i64,
    total_pages: i64,
}

impl From<ExternalSource> for ExternalSourceResponse {
    fn from(source: ExternalSource) -> Self {
        Self {
            id: source.id,
            name: source.name,
        }
    }
}

impl From<AlbumCopy> for AlbumCopyResponse {
    fn from(copy: AlbumCopy) -> Self {
        Self {
            id: copy.id,
            state_record: copy.state_record.map(|state| state.as_str()),
            state_cover: copy.state_cover.map(|state| state.as_str()),
            acquisition_month_year: copy.acquisition_month_year,
            created_at: copy.created_at,
            updated_at: copy.updated_at,
        }
    }
}

impl From<Pressing> for CollectionAlbumResponse {
    fn from(pressing: Pressing) -> Self {
        let copies: Vec<AlbumCopyResponse> = pressing.copies.into_iter().map(Into::into).collect();
        Self {
            external_album_id: pressing.external_album_id,
            external_source_id: pressing.external_source.id,
            external_source: pressing.external_source.into(),
            title: pressing.title,
            image_url: pressing.image_url,
            id: pressing.id,
            created_at: pressing.created_at,
            updated_at: pressing.updated_at,
            collections_count: 0,
            wishlist_count: 0,
            copies_count: copies.len(),
            copies,
            external_master_id: pressing.external_master_id,
            pressing_confirmed: pressing.pressing_confirmed,
            release_year: pressing.release_year,
            country: pressing.country,
            label: pressing.label,
            catno: pressing.catno,
            formats: pressing.formats,
        }
    }
}

impl From<Record> for CollectionRecordResponse {
    fn from(record: Record) -> Self {
        let first = record.first();
        let (title, image_url) = (first.title.clone(), first.image_url.clone());
        let (created_at, updated_at) = (record.created_at(), record.updated_at());
        let copies_count = record.copies_count();
        let (work_key, pressings) = record.into_parts();
        let pressings: Vec<CollectionAlbumResponse> =
            pressings.into_iter().map(Into::into).collect();
        Self {
            work_key,
            title,
            image_url,
            pressings_count: pressings.len(),
            pressings,
            copies_count,
            created_at,
            updated_at,
        }
    }
}

impl From<CollectionArtist> for CollectionArtistResponse {
    fn from(artist: CollectionArtist) -> Self {
        Self {
            id: artist.id,
            external_artist_id: artist.external_artist_id,
            title: artist.title,
            image_url: artist.image_url,
            external_source: artist.external_source.into(),
            created_at: artist.created_at,
            updated_at: artist.updated_at,
            collections_count: 0,
        }
    }
}

impl<D, T: From<D>> From<Page<D>> for PageResponse<T> {
    fn from(page: Page<D>) -> Self {
        Self {
            items: page.items.into_iter().map(Into::into).collect(),
            total: page.total,
            page: page.page,
            limit: page.limit,
            total_pages: page.total_pages,
        }
    }
}

impl From<Owner> for OwnerResponse {
    fn from(owner: Owner) -> Self {
        Self {
            username: owner.username,
            user_uuid: owner.user_uuid,
        }
    }
}

impl From<CollectionDetails> for CollectionDetailResponse {
    fn from(collection: CollectionDetails) -> Self {
        Self {
            id: collection.id,
            name: collection.name,
            description: collection.description,
            is_public: collection.is_public,
            share_token: collection.share_token,
            mood_id: collection.mood_id,
            owner_uuid: collection.owner.user_uuid.clone(),
            owner: collection.owner.into(),
            likes_count: collection.likes_count,
            is_liked_by_user: collection.is_liked,
            created_at: collection.created_at,
            updated_at: collection.updated_at,
        }
    }
}

pub async fn details(
    session: CurrentMember,
    PathId(id): PathId,
    State(state): State<AppState>,
) -> Result<(SetCookies, Json<CollectionDetailResponse>), ApiError> {
    let collection = state.collections.details(session.member.id, id).await?;
    Ok((session.cookie, Json(collection.into())))
}

/// `page` above 0, `limit` from 1 to 100 (10 by default)
fn paging(params: &QueryParams) -> Result<(i64, i64), ApiError> {
    let page = params.int_within("page", 1, 1..=i64::MAX)?;
    let limit = params.int_within("limit", 10, 1..=100)?;
    Ok((page, limit))
}

/// The member's own collections, newest first
pub async fn member_collections(
    session: CurrentMember,
    State(state): State<AppState>,
    params: QueryParams,
) -> Result<(SetCookies, Json<PaginatedCollectionListResponse>), ApiError> {
    let (page, limit) = paging(&params)?;
    let cards = state
        .collections
        .member_collections(session.member.id, page, limit)
        .await?;
    Ok((session.cookie, Json(cards.into())))
}

/// The community: public collections of the others. `sort_by` is updated_at, created_at or
/// likes_count, anything else the first.
pub async fn public_collections(
    session: CurrentMember,
    State(state): State<AppState>,
    params: QueryParams,
) -> Result<(SetCookies, Json<PaginatedCollectionListResponse>), ApiError> {
    let (page, limit) = paging(&params)?;
    let order = PublicOrder::from_param(params.text("sort_by"));
    let cards = state
        .collections
        .public_collections(session.member.id, order, page, limit)
        .await?;
    Ok((session.cookie, Json(cards.into())))
}

/// `page` above 0, `limit` from 1 to 50 (12 by default), `sort_order` oldest, artist or title
/// (from A to Z), or anything else for newest
pub async fn records(
    session: CurrentMember,
    PathId(id): PathId,
    State(state): State<AppState>,
    params: QueryParams,
) -> Result<(SetCookies, Json<PageResponse<CollectionRecordResponse>>), ApiError> {
    let page = params.int_within("page", 1, 1..=i64::MAX)?;
    let limit = params.int_within("limit", 12, 1..=50)?;
    let order = AddedOrder::from_param(params.text("sort_order"));
    let records = state
        .collections
        .records(session.member.id, id, order, page, limit)
        .await?;
    Ok((session.cookie, Json(records.into())))
}

/// The same parameters as the records
pub async fn artists(
    session: CurrentMember,
    PathId(id): PathId,
    State(state): State<AppState>,
    params: QueryParams,
) -> Result<(SetCookies, Json<PageResponse<CollectionArtistResponse>>), ApiError> {
    let page = params.int_within("page", 1, 1..=i64::MAX)?;
    let limit = params.int_within("limit", 12, 1..=50)?;
    let order = AddedOrder::from_param(params.text("sort_order"));
    let artists = state
        .collections
        .artists(session.member.id, id, order, page, limit)
        .await?;
    Ok((session.cookie, Json(artists.into())))
}

/// `q` required, `search_type` both by default
pub async fn search(
    session: CurrentMember,
    PathId(id): PathId,
    State(state): State<AppState>,
    params: QueryParams,
) -> Result<(SetCookies, Json<CollectionSearchResponse>), ApiError> {
    let query = params.required_text("q")?;
    let search_type = params.text("search_type").unwrap_or("both");
    let SearchResults { albums, artists } = state
        .collections
        .search(session.member.id, id, query, search_type)
        .await?;
    let response = CollectionSearchResponse {
        albums: albums.into_iter().map(Into::into).collect(),
        artists: artists.into_iter().map(Into::into).collect(),
        query: query.to_owned(),
        search_type: search_type.to_owned(),
    };
    Ok((session.cookie, Json(response)))
}

/// No body is read: one sent is ignored, even broken
pub async fn like(
    session: CurrentMember,
    PathId(id): PathId,
    State(state): State<AppState>,
) -> Result<(SetCookies, Json<LikeStatusResponse>), ApiError> {
    let likes_count = state.collections.like(session.member.id, id).await?;
    vinylkeeper_application::activity!(
        session.member.username,
        "liked collection #{id} ({likes_count} likes)"
    );
    let response = LikeStatusResponse {
        collection_id: id,
        liked: true,
        likes_count,
        last_liked_at: None,
    };
    Ok((session.cookie, Json(response)))
}

pub async fn unlike(
    session: CurrentMember,
    PathId(id): PathId,
    State(state): State<AppState>,
) -> Result<(SetCookies, Json<LikeStatusResponse>), ApiError> {
    let likes_count = state.collections.unlike(session.member.id, id).await?;
    let response = LikeStatusResponse {
        collection_id: id,
        liked: false,
        likes_count,
        last_liked_at: None,
    };
    Ok((session.cookie, Json(response)))
}
