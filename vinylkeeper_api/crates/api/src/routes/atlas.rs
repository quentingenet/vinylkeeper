//! The Vinyl Atlas: reading is open to visitors, likes are for members (app/endpoints/atlas.py)

use axum::Json;
use axum::extract::State;
use serde::Serialize;
use time::OffsetDateTime;
use vinylkeeper_application::atlas::LikeChange;
use vinylkeeper_domain::atlas::{MapPlace, PlaceType, PublicPlace};

use crate::cookies::SetCookies;
use crate::error::ApiError;
use crate::json::{serialize_datetime, serialize_float, serialize_optional_float};
use crate::path::PathId;
use crate::query::QueryParams;
use crate::session::{CurrentMember, OptionalMember};
use crate::state::AppState;

// Fields in the order of the Pydantic schemas, which is the order of the JSON keys

#[derive(Serialize)]
pub struct PlaceTypeResponse {
    id: i32,
    name: String,
}

#[derive(Serialize)]
pub struct PlaceMapResponse {
    id: i32,
    #[serde(serialize_with = "serialize_float")]
    latitude: f64,
    #[serde(serialize_with = "serialize_float")]
    longitude: f64,
    city: String,
    country: String,
    name: String,
    place_type: String,
}

#[derive(Serialize)]
pub struct PublicPlaceResponse {
    name: String,
    address: String,
    city: String,
    country: String,
    #[serde(serialize_with = "serialize_optional_float")]
    latitude: Option<f64>,
    #[serde(serialize_with = "serialize_optional_float")]
    longitude: Option<f64>,
    description: Option<String>,
    source_url: Option<String>,
    id: i32,
    place_type: PlaceTypeResponse,
    likes_count: i64,
    is_liked: bool,
    #[serde(serialize_with = "serialize_datetime")]
    created_at: OffsetDateTime,
    #[serde(serialize_with = "serialize_datetime")]
    updated_at: OffsetDateTime,
}

/// PlaceLikeStatusResponse
#[derive(Serialize)]
pub struct PlaceLikeStatusResponse {
    place_id: i32,
    likes_count: i64,
    message: String,
    is_liked: bool,
}

impl PlaceLikeStatusResponse {
    fn new(place_id: i32, change: LikeChange, is_liked: bool) -> Self {
        let message = match (is_liked, change.changed) {
            (true, true) => "Successfully liked",
            (true, false) => "Already liked",
            (false, true) => "Successfully unliked",
            (false, false) => "Not liked",
        };
        Self {
            place_id,
            likes_count: change.likes_count,
            message: format!("{message} {}", change.place_name),
            is_liked,
        }
    }
}

impl From<PlaceType> for PlaceTypeResponse {
    fn from(place_type: PlaceType) -> Self {
        Self {
            id: place_type.id,
            name: place_type.name,
        }
    }
}

impl From<MapPlace> for PlaceMapResponse {
    fn from(place: MapPlace) -> Self {
        Self {
            id: place.id,
            latitude: place.latitude,
            longitude: place.longitude,
            city: place.city,
            country: place.country,
            name: place.name,
            place_type: place.place_type,
        }
    }
}

impl From<PublicPlace> for PublicPlaceResponse {
    fn from(public: PublicPlace) -> Self {
        let place = public.place;
        Self {
            name: place.name,
            address: place.address,
            city: place.city,
            country: place.country,
            latitude: place.latitude,
            longitude: place.longitude,
            description: place.description,
            source_url: place.source_url,
            id: place.id,
            place_type: place.place_type.into(),
            likes_count: public.likes_count,
            is_liked: public.is_liked,
            created_at: place.created_at,
            updated_at: place.updated_at,
        }
    }
}

pub async fn place_types(
    State(state): State<AppState>,
) -> Result<Json<Vec<PlaceTypeResponse>>, ApiError> {
    let place_types = state.atlas.place_types().await?;
    Ok(Json(place_types.into_iter().map(Into::into).collect()))
}

// The session comes first among the extractors: FastAPI resolves it before it validates the
// query, so a bad token gets a 401 even when a parameter is missing.

/// The map is the same for everyone, but a session that is there is still checked
pub async fn map_places(
    session: OptionalMember,
    State(state): State<AppState>,
) -> Result<(SetCookies, Json<Vec<PlaceMapResponse>>), ApiError> {
    let places = state.atlas.map_places().await?;
    Ok((
        session.cookie,
        Json(places.into_iter().map(Into::into).collect()),
    ))
}

/// is_liked tells a member which spots they like. It is false for visitors.
pub async fn places_by_location(
    session: OptionalMember,
    State(state): State<AppState>,
    params: QueryParams,
) -> Result<(SetCookies, Json<Vec<PublicPlaceResponse>>), ApiError> {
    let country = params.required_text("country")?;
    let city = params.required_text("city")?;
    let viewer = session.member.as_ref().map(|member| member.id);
    let places = state
        .atlas
        .places_by_location(country, city, viewer)
        .await?;
    Ok((
        session.cookie,
        Json(places.into_iter().map(Into::into).collect()),
    ))
}

// The id is read after the session: FastAPI answers 401 before it validates the path. Any body
// is ignored, even broken JSON, since the endpoints declare none.

/// Liking twice is not an error, the answer says so
pub async fn like_place(
    session: CurrentMember,
    PathId(place_id): PathId,
    State(state): State<AppState>,
) -> Result<(SetCookies, Json<PlaceLikeStatusResponse>), ApiError> {
    let change = state.atlas.like(session.member.id, place_id).await?;
    vinylkeeper_application::activity!(
        session.member.username,
        "liked Atlas spot #{place_id} ({} likes)",
        change.likes_count
    );
    let response = PlaceLikeStatusResponse::new(place_id, change, true);
    Ok((session.cookie, Json(response)))
}

pub async fn unlike_place(
    session: CurrentMember,
    PathId(place_id): PathId,
    State(state): State<AppState>,
) -> Result<(SetCookies, Json<PlaceLikeStatusResponse>), ApiError> {
    let change = state.atlas.unlike(session.member.id, place_id).await?;
    let response = PlaceLikeStatusResponse::new(place_id, change, false);
    Ok((session.cookie, Json(response)))
}
