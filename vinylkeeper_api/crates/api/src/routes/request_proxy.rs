//! The routes of app/endpoints/request_proxy.py: Discogs search and details for the add dialog

use axum::Json;
use axum::extract::{Path, State};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use vinylkeeper_application::music_search::{
    AlbumMetadata, ArtistMetadata, SEARCH_MAX_PAGES, SearchHit, SearchPage, SearchRequest, Track,
};
use vinylkeeper_domain::discogs::SOURCE;

use crate::body::MemberJson;
use crate::cookies::SetCookies;
use crate::error::ApiError;
use crate::fields::field;
use crate::lax;
use crate::session::CurrentMember;
use crate::state::AppState;

/// SearchQuery; unknown keys are ignored
#[derive(Deserialize)]
pub struct SearchBody {
    #[serde(deserialize_with = "query")]
    query: String,
    #[serde(default, deserialize_with = "flag")]
    is_artist: bool,
    #[serde(default = "first_page", deserialize_with = "page")]
    page: i64,
    #[serde(default, deserialize_with = "flag")]
    barcode: bool,
}

fn first_page() -> i64 {
    1
}

field!(query -> String, |value| match value {
    Value::String(text) => Ok(text),
    _ => Err("not a string"),
});
field!(flag -> bool, |value| lax::bool_value(&value).ok_or("not a bool"));
field!(page -> i64, |value| lax::int_value(&value)
    .filter(|page| (1..=SEARCH_MAX_PAGES).contains(page))
    .ok_or("not a page between 1 and 50"));

/// A field of the schema that Discogs never fills here: always null
type Unset = Option<()>;

/// A new uuid4, as the default_factory of the schemas gives one to each object
fn uuid4() -> String {
    uuid::Uuid::new_v4().to_string()
}

/// Artist of request_proxy_schema.py, the artist of a release found
#[derive(Serialize)]
struct ArtistResponse {
    uuid: String,
    id: &'static str,
    name: String,
    link: Unset,
    picture: Unset,
    picture_small: Unset,
    picture_medium: Unset,
    picture_big: Unset,
    picture_xl: Unset,
    tracklist: Unset,
    #[serde(rename = "type")]
    kind: &'static str,
}

/// DiscogsData
#[derive(Serialize)]
struct HitResponse {
    uuid: String,
    id: String,
    name: Option<String>,
    title: Option<String>,
    link: Unset,
    picture: Option<String>,
    picture_small: Unset,
    picture_medium: Option<String>,
    picture_big: Unset,
    picture_xl: Unset,
    nb_album: Unset,
    nb_fan: Unset,
    radio: Unset,
    tracklist: Unset,
    md5_image: Unset,
    genre_id: Unset,
    nb_tracks: Unset,
    record_type: Unset,
    explicit_lyrics: Unset,
    artist: Option<ArtistResponse>,
    #[serde(rename = "type")]
    kind: Option<&'static str>,
    year: Option<String>,
    country: Option<String>,
    label: Option<String>,
    catno: Option<String>,
    formats: Vec<String>,
    master_id: Option<String>,
}

impl From<SearchHit> for HitResponse {
    fn from(hit: SearchHit) -> Self {
        Self {
            uuid: uuid4(),
            id: hit.id,
            name: hit.name,
            title: hit.title,
            link: None,
            picture: hit.picture,
            picture_small: None,
            picture_medium: hit.picture_medium,
            picture_big: None,
            picture_xl: None,
            nb_album: None,
            nb_fan: None,
            radio: None,
            tracklist: None,
            md5_image: None,
            genre_id: None,
            nb_tracks: None,
            record_type: None,
            explicit_lyrics: None,
            artist: hit.artist.map(|name| ArtistResponse {
                uuid: uuid4(),
                id: "",
                name,
                link: None,
                picture: None,
                picture_small: None,
                picture_medium: None,
                picture_big: None,
                picture_xl: None,
                tracklist: None,
                kind: "artist",
            }),
            kind: hit.kind.map(|kind| kind.name()),
            year: hit.year,
            country: hit.country,
            label: hit.label,
            catno: hit.catno,
            formats: hit.formats,
            master_id: hit.master_id,
        }
    }
}

/// SearchResultsPage
#[derive(Serialize)]
pub struct PageResponse {
    items: Vec<HitResponse>,
    page: i64,
    total_pages: i64,
}

impl From<SearchPage> for PageResponse {
    fn from(page: SearchPage) -> Self {
        Self {
            items: page.items.into_iter().map(HitResponse::from).collect(),
            page: page.page,
            total_pages: page.total_pages,
        }
    }
}

/// ArtistMetadata
#[derive(Serialize)]
pub struct ArtistMetadataResponse {
    id: String,
    title: String,
    image_url: Option<String>,
    biography: String,
    genres: Vec<String>,
    country: Option<String>,
    wikipedia_url: Unset,
    external_id: Unset,
    external_url: Option<String>,
    members: Vec<String>,
    active_years: Option<String>,
    aliases: Vec<String>,
    source: &'static str,
}

impl From<ArtistMetadata> for ArtistMetadataResponse {
    fn from(artist: ArtistMetadata) -> Self {
        Self {
            id: artist.id,
            title: artist.title,
            image_url: artist.image_url,
            biography: artist.biography,
            genres: artist.genres,
            country: artist.country,
            wikipedia_url: None,
            external_id: None,
            external_url: artist.external_url,
            members: artist.members,
            active_years: artist.active_years,
            aliases: artist.aliases,
            source: SOURCE,
        }
    }
}

/// Track
#[derive(Serialize)]
struct TrackResponse {
    position: String,
    title: String,
    duration: String,
}

impl From<Track> for TrackResponse {
    fn from(track: Track) -> Self {
        Self {
            position: track.position,
            title: track.title,
            duration: track.duration,
        }
    }
}

/// AlbumMetadata
#[derive(Serialize)]
pub struct AlbumMetadataResponse {
    id: String,
    title: String,
    artist: String,
    year: String,
    image_url: Option<String>,
    genres: Vec<String>,
    styles: Vec<String>,
    tracklist: Vec<TrackResponse>,
    source: &'static str,
    country: Option<String>,
    label: Option<String>,
    catno: Option<String>,
    formats: Vec<String>,
    barcode: Option<String>,
    matrix: Vec<String>,
    released: Option<String>,
}

impl From<AlbumMetadata> for AlbumMetadataResponse {
    fn from(album: AlbumMetadata) -> Self {
        Self {
            id: album.id,
            title: album.title,
            artist: album.artist,
            year: album.year,
            image_url: album.image_url,
            genres: album.genres,
            styles: album.styles,
            tracklist: album
                .tracklist
                .into_iter()
                .map(TrackResponse::from)
                .collect(),
            source: SOURCE,
            country: album.edition.country,
            label: album.edition.label,
            catno: album.edition.catno,
            formats: album.edition.formats,
            barcode: album.marks.barcode,
            matrix: album.marks.matrix,
            released: album.marks.released,
        }
    }
}

pub async fn search(
    State(state): State<AppState>,
    request: MemberJson<SearchBody>,
) -> Result<(SetCookies, Json<PageResponse>), ApiError> {
    let MemberJson { session, body } = request;
    let request = SearchRequest {
        query: body.query,
        is_artist: body.is_artist,
        page: body.page,
        barcode: body.barcode,
    };
    let page = state.music_search.search(&request).await?;
    Ok((session.cookie, Json(page.into())))
}

pub async fn artist(
    session: CurrentMember,
    Path(artist_id): Path<String>,
    State(state): State<AppState>,
) -> Result<(SetCookies, Json<ArtistMetadataResponse>), ApiError> {
    let artist = state.music_search.artist(&artist_id).await?;
    Ok((session.cookie, Json(artist.into())))
}

pub async fn album(
    session: CurrentMember,
    Path(album_id): Path<String>,
    State(state): State<AppState>,
) -> Result<(SetCookies, Json<AlbumMetadataResponse>), ApiError> {
    let album = state.music_search.album(&album_id).await?;
    Ok((session.cookie, Json(album.into())))
}
