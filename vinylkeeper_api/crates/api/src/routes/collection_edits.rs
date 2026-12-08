//! Creating and editing collections (the write routes of app/endpoints/collections.py)

use axum::Json;
use axum::extract::State;
use axum::http::StatusCode;
use axum::http::header::{CONTENT_TYPE, HeaderName};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use vinylkeeper_application::collection_edits::{CollectionChanges, NewCollection};

use vinylkeeper_domain::text::python_repr;

use crate::body::MemberJson;
use crate::cookies::SetCookies;
use crate::error::ApiError;
use crate::fields::{boolean, field, optional_id, optional_text, sent, text};
use crate::lax::int_value;
use crate::path::{LaterPathId, PathId, PathPair, in_table};
use crate::session::CurrentMember;
use crate::state::AppState;

/// CollectionCreate. Unknown keys are ignored: an owner_id sent changes nothing.
#[derive(Deserialize)]
pub struct CollectionCreateRequest {
    #[serde(deserialize_with = "name")]
    name: String,
    #[serde(default, deserialize_with = "description")]
    description: Option<String>,
    #[serde(default, deserialize_with = "is_public")]
    is_public: bool,
    #[serde(default, deserialize_with = "mood_id")]
    mood_id: Option<i64>,
    #[serde(default, deserialize_with = "ids")]
    album_ids: Vec<i64>,
    #[serde(default, deserialize_with = "ids")]
    artist_ids: Vec<i64>,
}

/// CollectionUpdate. A key left out stays None, a key sent as null is Some(None).
#[derive(Deserialize)]
pub struct CollectionUpdateRequest {
    #[serde(default, deserialize_with = "sent_name")]
    name: Option<Option<String>>,
    #[serde(default, deserialize_with = "sent_description")]
    description: Option<Option<String>>,
    #[serde(default, deserialize_with = "sent_is_public")]
    is_public: Option<Option<bool>>,
    #[serde(default, deserialize_with = "sent_mood_id")]
    mood_id: Option<Option<i64>>,
}

impl CollectionUpdateRequest {
    /// The model validator of CollectionUpdate: at least one value that is not None
    fn has_a_value(&self) -> bool {
        fn set<T>(field: &Option<Option<T>>) -> bool {
            matches!(field, Some(Some(_)))
        }
        set(&self.name) || set(&self.description) || set(&self.is_public) || set(&self.mood_id)
    }
}

/// CollectionVisibilityUpdate
#[derive(Deserialize)]
pub struct VisibilityRequest {
    #[serde(deserialize_with = "is_public")]
    is_public: bool,
}

/// CollectionCreateResponse
#[derive(Serialize)]
pub struct CollectionCreateResponse {
    message: &'static str,
    collection_id: i32,
}

/// CollectionCopyResponse
#[derive(Serialize)]
pub struct CollectionCopyResponse {
    message: &'static str,
    collection_id: i32,
    name: String,
}

/// MessageResponse
#[derive(Serialize)]
pub struct MessageResponse {
    message: &'static str,
}

/// Optional[str] with min_length=1 and max_length=255, kept as sent: the model strips it
fn update_name(value: Value) -> Result<String, &'static str> {
    match value {
        Value::String(name) if (1..=255).contains(&name.chars().count()) => Ok(name),
        _ => Err("not a string of 1 to 255 characters"),
    }
}

/// Optional[List[int]] whose ints are all above 0. null is no id at all.
fn id_list(value: Value) -> Result<Vec<i64>, &'static str> {
    match value {
        Value::Null => Ok(Vec::new()),
        Value::Array(items) => items
            .iter()
            .map(|item| match int_value(item) {
                Some(id) if id > 0 => Ok(id),
                _ => Err("not an int above 0"),
            })
            .collect(),
        _ => Err("not a list"),
    }
}

field!(name -> String, |value| text(value, 255));
field!(description -> Option<String>, |value| optional_text(value, 255));
field!(is_public -> bool, |value| boolean(value));
field!(mood_id -> Option<i64>, |value| optional_id(value));
field!(ids -> Vec<i64>, |value| id_list(value));
field!(sent_name -> Option<Option<String>>, |value| sent(value, update_name));
field!(sent_description -> Option<Option<String>>, |value| optional_text(value, 255).map(Some));
field!(sent_is_public -> Option<Option<bool>>, |value| sent(value, boolean));
field!(sent_mood_id -> Option<Option<i64>>, |value| optional_id(value).map(Some));

impl From<CollectionCreateRequest> for NewCollection {
    fn from(request: CollectionCreateRequest) -> Self {
        Self {
            name: request.name,
            description: request.description,
            is_public: request.is_public,
            mood_id: request.mood_id,
            album_ids: request.album_ids,
            artist_ids: request.artist_ids,
        }
    }
}

impl From<CollectionUpdateRequest> for CollectionChanges {
    fn from(request: CollectionUpdateRequest) -> Self {
        Self {
            name: request.name,
            description: request.description,
            is_public: request.is_public,
            mood_id: request.mood_id,
        }
    }
}

fn visibility(is_public: bool) -> &'static str {
    if is_public { "public" } else { "private" }
}

pub async fn create(
    State(state): State<AppState>,
    request: MemberJson<CollectionCreateRequest>,
) -> Result<(StatusCode, SetCookies, Json<CollectionCreateResponse>), ApiError> {
    let MemberJson { session, body } = request;
    let collection = NewCollection::from(body);
    let id = state
        .collection_edits
        .create(session.member.id, &collection)
        .await?;
    vinylkeeper_application::activity!(
        session.member.username,
        "created collection #{id} {} ({})",
        python_repr(&collection.name),
        visibility(collection.is_public)
    );
    let response = CollectionCreateResponse {
        message: "Collection created successfully",
        collection_id: id,
    };
    Ok((StatusCode::CREATED, session.cookie, Json(response)))
}

pub async fn update(
    State(state): State<AppState>,
    collection_id: LaterPathId,
    request: MemberJson<CollectionUpdateRequest>,
) -> Result<(SetCookies, Json<MessageResponse>), ApiError> {
    let MemberJson { session, body } = request;
    if !body.has_a_value() {
        return Err(ApiError::validation());
    }
    let collection_id = collection_id.get()?;
    let made = body.is_public;
    state
        .collection_edits
        .update(session.member.id, collection_id, body.into())
        .await?;
    // A null is_public cannot get this far: the constraint refuses it
    if let Some(Some(is_public)) = made {
        vinylkeeper_application::activity!(
            session.member.username,
            "made collection #{collection_id} {}",
            visibility(is_public)
        );
    }
    let response = MessageResponse {
        message: "Collection updated successfully",
    };
    Ok((session.cookie, Json(response)))
}

pub async fn switch_area(
    State(state): State<AppState>,
    collection_id: LaterPathId,
    request: MemberJson<VisibilityRequest>,
) -> Result<(SetCookies, Json<MessageResponse>), ApiError> {
    let MemberJson { session, body } = request;
    let collection_id = collection_id.get()?;
    let changes = CollectionChanges {
        is_public: Some(Some(body.is_public)),
        ..CollectionChanges::default()
    };
    state
        .collection_edits
        .update(session.member.id, collection_id, changes)
        .await?;
    let response = MessageResponse {
        message: "Collection visibility updated successfully",
    };
    Ok((session.cookie, Json(response)))
}

/// A 204 keeps the content type of the JSON response class, as in FastAPI
type NoContent = (StatusCode, SetCookies, [(HeaderName, &'static str); 1]);

fn no_content(cookie: SetCookies) -> NoContent {
    (
        StatusCode::NO_CONTENT,
        cookie,
        [(CONTENT_TYPE, "application/json")],
    )
}

/// No body is read: one sent is ignored
pub async fn delete(
    session: CurrentMember,
    PathId(collection_id): PathId,
    State(state): State<AppState>,
) -> Result<(SetCookies, Json<MessageResponse>), ApiError> {
    state
        .collection_edits
        .delete(session.member.id, collection_id)
        .await?;
    vinylkeeper_application::activity!(
        session.member.username,
        "deleted collection #{collection_id}"
    );
    let response = MessageResponse {
        message: "Collection deleted successfully",
    };
    Ok((session.cookie, Json(response)))
}

/// No body is read: one sent is ignored
pub async fn save_copy(
    session: CurrentMember,
    PathId(collection_id): PathId,
    State(state): State<AppState>,
) -> Result<(StatusCode, SetCookies, Json<CollectionCopyResponse>), ApiError> {
    let (id, name) = state
        .collection_edits
        .save_copy(session.member.id, collection_id)
        .await?;
    vinylkeeper_application::activity!(
        session.member.username,
        "saved a copy of collection #{collection_id} as #{id}"
    );
    let response = CollectionCopyResponse {
        message: "Collection saved",
        collection_id: id,
        name,
    };
    Ok((StatusCode::CREATED, session.cookie, Json(response)))
}

pub async fn remove_album(
    session: CurrentMember,
    PathPair(collection_id, album_id): PathPair,
    State(state): State<AppState>,
) -> Result<NoContent, ApiError> {
    let collection_id = in_table(collection_id)?;
    state
        .collection_edits
        .remove_album(session.member.id, collection_id, album_id)
        .await?;
    vinylkeeper_application::activity!(
        session.member.username,
        "removed album #{album_id} from collection #{collection_id}"
    );
    Ok(no_content(session.cookie))
}

pub async fn remove_artist(
    session: CurrentMember,
    PathPair(collection_id, artist_id): PathPair,
    State(state): State<AppState>,
) -> Result<NoContent, ApiError> {
    let collection_id = in_table(collection_id)?;
    state
        .collection_edits
        .remove_artist(session.member.id, collection_id, artist_id)
        .await?;
    vinylkeeper_application::activity!(
        session.member.username,
        "removed artist #{artist_id} from collection #{collection_id}"
    );
    Ok(no_content(session.cookie))
}
