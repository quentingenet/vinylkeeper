//! The routes of app/endpoints/spinning_now.py, and the community scope added since: without
//! `scope` both answer as before, on the member's own collections.

use axum::Json;
use axum::extract::State;
use serde::Serialize;
use vinylkeeper_application::error::AppError;
use vinylkeeper_application::spinning_now::SpinningOptions;
use vinylkeeper_domain::spinning::{
    DEFAULT_LIMIT, MAX_PAGE, Shuffle, SpinningAlbum, SpinningFilters, SpinningScope,
};

use crate::cookies::SetCookies;
use crate::error::ApiError;
use crate::query::QueryParams;
use crate::session::CurrentMember;
use crate::state::AppState;

/// MoodOption
#[derive(Serialize)]
struct MoodOptionResponse {
    name: String,
    description: Option<String>,
    albums_count: i64,
}

/// EraOption
#[derive(Serialize)]
struct EraOptionResponse {
    decade: i32,
    albums_count: i64,
}

/// GenreOption
#[derive(Serialize)]
struct GenreOptionResponse {
    name: String,
    albums_count: i64,
}

/// CollectionOption
#[derive(Serialize)]
struct CollectionOptionResponse {
    id: i32,
    name: String,
    albums_count: i64,
}

/// SpinningNowOptionsResponse
#[derive(Serialize)]
pub struct OptionsResponse {
    total_albums: i64,
    moods: Vec<MoodOptionResponse>,
    eras: Vec<EraOptionResponse>,
    genres: Vec<GenreOptionResponse>,
    collections: Vec<CollectionOptionResponse>,
}

impl From<SpinningOptions> for OptionsResponse {
    fn from(options: SpinningOptions) -> Self {
        Self {
            total_albums: options.total_albums,
            moods: options
                .moods
                .into_iter()
                .map(|mood| MoodOptionResponse {
                    name: mood.name,
                    description: mood.description,
                    albums_count: mood.count,
                })
                .collect(),
            eras: options
                .eras
                .into_iter()
                .map(|era| EraOptionResponse {
                    decade: era.decade,
                    albums_count: era.count,
                })
                .collect(),
            genres: options
                .genres
                .into_iter()
                .map(|genre| GenreOptionResponse {
                    name: genre.label,
                    albums_count: genre.count,
                })
                .collect(),
            collections: options
                .collections
                .into_iter()
                .map(|collection| CollectionOptionResponse {
                    id: collection.id,
                    name: collection.name,
                    albums_count: collection.count,
                })
                .collect(),
        }
    }
}

/// CollectionRef, of Spinning now and of the dashboard
#[derive(Serialize)]
pub struct CollectionRefResponse {
    pub id: i32,
    pub name: String,
}

/// SpinningNowAlbum
#[derive(Serialize)]
struct SpinningAlbumResponse {
    id: i32,
    external_album_id: String,
    external_master_id: Option<String>,
    title: Option<String>,
    artist_name: Option<String>,
    image_url: Option<String>,
    year: Option<i16>,
    genres: Vec<String>,
    styles: Vec<String>,
    moods: Vec<String>,
    collections: Vec<CollectionRefResponse>,
}

impl From<SpinningAlbum> for SpinningAlbumResponse {
    fn from(album: SpinningAlbum) -> Self {
        Self {
            year: album.year(),
            id: album.id,
            external_album_id: album.external_album_id,
            external_master_id: album.external_master_id,
            title: album.title,
            artist_name: album.artist_name,
            image_url: album.image_url,
            genres: album.genres.unwrap_or_default(),
            styles: album.styles.unwrap_or_default(),
            moods: album.moods,
            collections: album
                .collections
                .into_iter()
                .map(|collection| CollectionRefResponse {
                    id: collection.id,
                    name: collection.name,
                })
                .collect(),
        }
    }
}

/// SpinningNowResponse
#[derive(Serialize)]
pub struct PickResponse {
    total: i64,
    items: Vec<SpinningAlbumResponse>,
}

/// `scope=mine|community` and `hide_owned`, a 422 for an unknown scope or a word that is no bool
fn scope_of(params: &QueryParams) -> Result<SpinningScope, ApiError> {
    let hide_owned = params.flag("hide_owned", false)?;
    SpinningScope::from_query(params.text("scope"), hide_owned).ok_or_else(ApiError::validation)
}

/// `seed`, and `page` from 1 when there is one: a page of nothing but a new draw makes no sense
fn shuffle_of(params: &QueryParams) -> Result<Option<Shuffle>, ApiError> {
    let page = params.optional_int("page", 1..=MAX_PAGE)?;
    match (params.text("seed"), page) {
        (None, None) => Ok(None),
        (None, Some(_)) => Err(ApiError::validation()),
        (Some(seed), page) => Shuffle::new(seed, page.unwrap_or(1))
            .map(Some)
            .ok_or_else(ApiError::validation),
    }
}

pub async fn options(
    session: CurrentMember,
    params: QueryParams,
    State(state): State<AppState>,
) -> Result<(SetCookies, Json<OptionsResponse>), ApiError> {
    let scope = scope_of(&params)?;
    let options = state.spinning_now.options(session.member.id, scope).await?;
    Ok((session.cookie, Json(options.into())))
}

pub async fn pick(
    session: CurrentMember,
    params: QueryParams,
    State(state): State<AppState>,
) -> Result<(SetCookies, Json<PickResponse>), ApiError> {
    let decades = params.ints("eras")?;
    let collections = params.ints("collections")?;
    let limit = match params.text("limit") {
        None => DEFAULT_LIMIT,
        Some(text) => crate::lax::int_text(text).ok_or_else(ApiError::validation)?,
    };
    let filters = SpinningFilters::validate(
        params.texts("moods"),
        decades,
        params.texts("genres"),
        collections,
        limit,
    )
    .map_err(AppError::InvalidFilters)?;
    // Read after the filters, so that the refusals of the filters keep coming first
    let filters = filters.within(scope_of(&params)?);
    let shuffle = shuffle_of(&params)?;
    let (total, albums) = state
        .spinning_now
        .pick(session.member.id, filters, limit, shuffle)
        .await?;
    let items = albums.into_iter().map(Into::into).collect();
    Ok((session.cookie, Json(PickResponse { total, items })))
}
