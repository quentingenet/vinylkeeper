//! Spots suggested and edited by members (create_place and update_place in
//! app/endpoints/atlas.py, schemas PlaceCreate and PlaceUpdate)

use axum::Json;
use axum::extract::State;
use axum::http::StatusCode;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use vinylkeeper_application::spots::{NewSpot, SpotChanges, Suggestion};
use vinylkeeper_domain::text::{is_http_url, python_strip};

use vinylkeeper_domain::text::python_repr;

use crate::body::MemberJson;
use crate::cookies::SetCookies;
use crate::error::ApiError;
use crate::fields::{field, optional_text, sent, text};
use crate::lax::{float_value, int_value};
use crate::path::LaterPathId;
use crate::routes::atlas::PublicPlaceResponse;
use crate::state::AppState;

/// PlaceCreate. Unknown keys are ignored: is_moderated or submitted_by_id sent by a client
/// change nothing.
#[derive(Deserialize)]
pub struct PlaceCreateRequest {
    #[serde(deserialize_with = "text_255")]
    name: String,
    #[serde(deserialize_with = "text_255")]
    address: String,
    #[serde(deserialize_with = "text_100")]
    city: String,
    #[serde(deserialize_with = "text_100")]
    country: String,
    #[serde(default, deserialize_with = "latitude")]
    latitude: Option<f64>,
    #[serde(default, deserialize_with = "longitude")]
    longitude: Option<f64>,
    #[serde(default, deserialize_with = "description")]
    description: Option<String>,
    #[serde(default, deserialize_with = "source_url")]
    source_url: Option<String>,
    #[serde(deserialize_with = "place_type_id")]
    place_type_id: i64,
}

/// PlaceUpdate, extra="forbid". A key left out stays None, a key sent as null is Some(None).
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PlaceUpdateRequest {
    #[serde(default, deserialize_with = "sent_text_255")]
    name: Option<Option<String>>,
    #[serde(default, deserialize_with = "sent_text_255")]
    address: Option<Option<String>>,
    #[serde(default, deserialize_with = "sent_text_100")]
    city: Option<Option<String>>,
    #[serde(default, deserialize_with = "sent_text_100")]
    country: Option<Option<String>>,
    #[serde(default, deserialize_with = "sent_latitude")]
    latitude: Option<Option<f64>>,
    #[serde(default, deserialize_with = "sent_longitude")]
    longitude: Option<Option<f64>>,
    #[serde(default, deserialize_with = "sent_description")]
    description: Option<Option<String>>,
    #[serde(default, deserialize_with = "sent_source_url")]
    source_url: Option<Option<String>>,
    #[serde(default, deserialize_with = "sent_place_type_id")]
    place_type_id: Option<Option<i64>>,
}

impl PlaceUpdateRequest {
    /// The model validator of PlaceUpdate: at least one value that is not None once validated.
    /// An empty source_url became None, so it does not count.
    pub(crate) fn has_a_value(&self) -> bool {
        fn set<T>(field: &Option<Option<T>>) -> bool {
            matches!(field, Some(Some(_)))
        }
        set(&self.name)
            || set(&self.address)
            || set(&self.city)
            || set(&self.country)
            || set(&self.latitude)
            || set(&self.longitude)
            || set(&self.description)
            || set(&self.source_url)
            || set(&self.place_type_id)
    }
}

impl From<PlaceCreateRequest> for NewSpot {
    fn from(request: PlaceCreateRequest) -> Self {
        Self {
            name: request.name,
            address: request.address,
            city: request.city,
            country: request.country,
            latitude: request.latitude,
            longitude: request.longitude,
            description: request.description,
            source_url: request.source_url,
            place_type_id: request.place_type_id,
        }
    }
}

impl From<PlaceUpdateRequest> for SpotChanges {
    fn from(request: PlaceUpdateRequest) -> Self {
        Self {
            name: request.name,
            address: request.address,
            city: request.city,
            country: request.country,
            latitude: request.latitude,
            longitude: request.longitude,
            description: request.description,
            source_url: request.source_url,
            place_type_id: request.place_type_id,
        }
    }
}

/// PlaceMutationResponse
#[derive(Serialize)]
pub struct PlaceMutationResponse {
    message: &'static str,
    place: PublicPlaceResponse,
}

// The checks of each field, on the JSON value as json.loads gives it

fn coordinate(value: Value, bound: f64) -> Result<Option<f64>, &'static str> {
    if value.is_null() {
        return Ok(None);
    }
    match float_value(&value) {
        // NaN fails both comparisons, as in Pydantic
        Some(number) if number >= -bound && number <= bound => Ok(Some(number)),
        _ => Err("not a coordinate"),
    }
}

/// Blank is None, anything else must be an http or https URL and is kept as sent
fn url(value: Value) -> Result<Option<String>, &'static str> {
    match optional_text(value, 255)? {
        Some(url) if python_strip(&url).is_empty() => Ok(None),
        Some(url) if is_http_url(&url) => Ok(Some(url)),
        Some(_) => Err("source_url must be a valid HTTP or HTTPS URL"),
        None => Ok(None),
    }
}

fn type_id(value: Value) -> Result<i64, &'static str> {
    match int_value(&value) {
        Some(id) if id > 0 => Ok(id),
        _ => Err("not an int above 0"),
    }
}

field!(text_255 -> String, |value| text(value, 255));
field!(text_100 -> String, |value| text(value, 100));
field!(latitude -> Option<f64>, |value| coordinate(value, 90.0));
field!(longitude -> Option<f64>, |value| coordinate(value, 180.0));
field!(description -> Option<String>, |value| optional_text(value, 600));
field!(source_url -> Option<String>, |value| url(value));
field!(place_type_id -> i64, |value| type_id(value));
field!(sent_text_255 -> Option<Option<String>>, |value| sent(value, |v| text(v, 255)));
field!(sent_text_100 -> Option<Option<String>>, |value| sent(value, |v| text(v, 100)));
field!(sent_place_type_id -> Option<Option<i64>>, |value| sent(value, type_id));
// These read null themselves. An empty URL is written as NULL, like null.
field!(sent_latitude -> Option<Option<f64>>, |value| coordinate(value, 90.0).map(Some));
field!(sent_longitude -> Option<Option<f64>>, |value| coordinate(value, 180.0).map(Some));
field!(sent_description -> Option<Option<String>>, |value| optional_text(value, 600).map(Some));
field!(sent_source_url -> Option<Option<String>>, |value| url(value).map(Some));

/// The spot waits for an admin, who is told after the response
pub async fn create_place(
    State(state): State<AppState>,
    request: MemberJson<PlaceCreateRequest>,
) -> Result<(StatusCode, SetCookies, Json<PlaceMutationResponse>), ApiError> {
    let MemberJson { session, body } = request;
    let (place, suggestion) = state.spots.create(&session.member, &body.into()).await?;
    vinylkeeper_application::activity!(
        session.member.username,
        "suggested Atlas spot #{} {} ({}, {})",
        place.place.id,
        python_repr(&place.place.name),
        place.place.city,
        place.place.country
    );
    notify_admin(&state, suggestion);
    let response = PlaceMutationResponse {
        message: "Spot added to the Atlas",
        place: place.into(),
    };
    Ok((StatusCode::CREATED, session.cookie, Json(response)))
}

/// The id is checked after the body, as FastAPI does. PATCH also reaches the fixed paths of the
/// Atlas (/api/atlas/map): FastAPI matches them to `/{place_id}`, then refuses the id.
pub async fn update_place(
    State(state): State<AppState>,
    place_id: LaterPathId,
    request: MemberJson<PlaceUpdateRequest>,
) -> Result<(SetCookies, Json<PlaceMutationResponse>), ApiError> {
    let MemberJson { session, body } = request;
    if !body.has_a_value() {
        return Err(ApiError::validation());
    }
    let place_id = place_id.get()?;
    let changes = SpotChanges::from(body);
    let edited = changes.sent().join(", ");
    let (place, suggestion) = state
        .spots
        .update(&session.member, place_id, changes)
        .await?;
    vinylkeeper_application::activity!(
        session.member.username,
        "edited their Atlas spot #{place_id} ({edited})"
    );
    if let Some(suggestion) = suggestion {
        notify_admin(&state, suggestion);
    }
    let response = PlaceMutationResponse {
        message: "Spot updated",
        place: place.into(),
    };
    Ok((session.cookie, Json(response)))
}

/// After the response: a slow or failing SMTP never delays the member
fn notify_admin(state: &AppState, suggestion: Suggestion) {
    let spots = state.spots.clone();
    tokio::spawn(async move { spots.notify_admin(&suggestion).await });
}
