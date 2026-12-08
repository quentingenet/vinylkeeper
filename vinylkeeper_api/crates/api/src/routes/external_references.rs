//! The collection routes of app/endpoints/external_references.py: an album or an artist picked
//! in a search goes into a collection, and the pressings of a work already owned are listed.

use axum::Json;
use axum::extract::State;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use time::OffsetDateTime;
use vinylkeeper_application::activity;
use vinylkeeper_application::collection_edits::CopyData;
use vinylkeeper_application::external_references::{
    AddOutcome, AddedToCollection, AlbumChoices, MovedWish,
};
use vinylkeeper_domain::discogs::{DiscogsReference, EntityKind, SOURCE, is_discogs_id};
use vinylkeeper_domain::records::OwnedPressing;
use vinylkeeper_domain::text::python_repr;

use crate::body::MemberJson;
use crate::cookies::SetCookies;
use crate::error::ApiError;
use crate::fields::field;
use crate::json::serialize_datetime;
use crate::lax::{bool_value, int_value};
use crate::path::{LaterPathId, PathInts, in_table};
use crate::query::QueryParams;
use crate::reference::ReferenceRequest;
use crate::routes::collection_copies::state;
use crate::routes::collections::CollectionAlbumResponse;
use crate::session::CurrentMember;
use crate::state::AppState;

/// AddToCollectionRequest: the reference, the condition of the copy and two choices
#[derive(Deserialize)]
pub struct AddToCollectionRequest {
    #[serde(flatten)]
    reference: ReferenceRequest,
    #[serde(default, deserialize_with = "album_data")]
    album_data: CopyData,
    #[serde(default, deserialize_with = "flag")]
    pressing_confirmed: bool,
    #[serde(default, deserialize_with = "flag")]
    add_copy: bool,
}

/// AlbumStateData, or null. The service drops the keys left at null (`exclude_none`), so a null
/// is the same as an absent key. The month is any string here, unlike the copy routes.
fn condition(value: Value) -> Result<CopyData, &'static str> {
    let fields = match value {
        Value::Null => return Ok(CopyData::default()),
        Value::Object(fields) => fields,
        _ => return Err("not an object"),
    };
    let sent_state = |key: &str| match fields.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(value) => state(value.clone()).map(|state| Some(Some(state))),
    };
    let acquisition_month_year = match fields.get("acquisition_month_year") {
        None | Some(Value::Null) => None,
        Some(Value::String(month)) => Some(Some(month.clone())),
        Some(_) => return Err("not a string"),
    };
    Ok(CopyData {
        state_record: sent_state("state_record")?,
        state_cover: sent_state("state_cover")?,
        acquisition_month_year,
    })
}

field!(album_data -> CopyData, |value| condition(value));
field!(flag -> bool, |value| bool_value(&value).ok_or("not a boolean"));

/// ReplacePressingRequest: a reference, of an album only
#[derive(Deserialize)]
pub struct ReplacePressingRequest {
    #[serde(flatten)]
    reference: ReferenceRequest,
}

/// MoveToCollectionRequest: no other key is allowed
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MoveToCollectionRequest {
    #[serde(deserialize_with = "collection_id")]
    collection_id: i64,
    #[serde(default = "sure", deserialize_with = "flag")]
    pressing_confirmed: bool,
}

/// The pressing got is the one wished, unless the member says otherwise
fn sure() -> bool {
    true
}

field!(collection_id -> i64, |value| match int_value(&value) {
    Some(id) if id > 0 => Ok(id),
    _ => Err("not an int above 0"),
});

/// CollectionItemResponse
#[derive(Serialize)]
pub struct CollectionItemResponse {
    id: i32,
    external_id: String,
    entity_type: &'static str,
    title: String,
    image_url: String,
    source: &'static str,
    #[serde(serialize_with = "serialize_datetime")]
    created_at: OffsetDateTime,
}

/// AddToCollectionResponse
#[derive(Serialize)]
pub struct AddToCollectionResponse {
    item: CollectionItemResponse,
    is_new: bool,
    message: String,
    entity_type: &'static str,
    collection_name: String,
}

impl AddToCollectionResponse {
    /// The item and the message name what was sent, not what is stored
    fn new(added: AddedToCollection, reference: DiscogsReference) -> Self {
        let kind = reference.kind.name();
        let title = &reference.title;
        let name = &added.collection_name;
        let message = match added.outcome {
            AddOutcome::Added => format!("Added {kind} '{title}' in collection '{name}'"),
            AddOutcome::AlreadyThere => {
                format!("Already have {kind} '{title}' in collection '{name}'")
            }
            AddOutcome::CopyAdded => {
                format!("Added another copy of '{title}' in collection '{name}'")
            }
        };
        Self {
            is_new: added.outcome != AddOutcome::AlreadyThere,
            message,
            entity_type: kind,
            item: CollectionItemResponse {
                id: added.item_id,
                external_id: reference.external_id,
                entity_type: kind,
                title: reference.title,
                image_url: reference.image_url,
                source: SOURCE,
                created_at: added.created_at,
            },
            collection_name: added.collection_name,
        }
    }
}

/// MoveToCollectionResponse
#[derive(Serialize)]
pub struct MoveToCollectionResponse {
    message: String,
    collection_id: i32,
    collection_name: String,
    external_id: String,
    entity_type: &'static str,
    already_in_collection: bool,
}

impl From<MovedWish> for MoveToCollectionResponse {
    fn from(moved: MovedWish) -> Self {
        let reference = moved.reference;
        let title = match (reference.title.as_str(), reference.kind) {
            ("", EntityKind::Album) => "This record",
            ("", EntityKind::Artist) => "This artist",
            (title, _) => title,
        };
        let name = &moved.collection_name;
        let message = match (moved.already_in_collection, reference.kind) {
            (false, _) => format!("“{title}” moved to “{name}”"),
            (true, EntityKind::Album) => {
                format!("“{title}” was in “{name}” already: one more copy added")
            }
            (true, EntityKind::Artist) => format!("“{title}” was in “{name}” already"),
        };
        Self {
            message,
            collection_id: moved.collection_id,
            collection_name: moved.collection_name,
            external_id: reference.external_id,
            entity_type: reference.kind.name(),
            already_in_collection: moved.already_in_collection,
        }
    }
}

/// OwnedPressingResponse
#[derive(Serialize)]
pub struct OwnedPressingResponse {
    collection_id: i32,
    collection_name: String,
    album_id: i32,
    external_album_id: String,
    title: Option<String>,
    same_release: bool,
    pressing_confirmed: bool,
    copies_count: i64,
    release_year: Option<i16>,
    country: Option<String>,
    label: Option<String>,
    catno: Option<String>,
    formats: Vec<String>,
}

impl From<OwnedPressing> for OwnedPressingResponse {
    fn from(owned: OwnedPressing) -> Self {
        Self {
            collection_id: owned.collection_id,
            collection_name: owned.collection_name,
            album_id: owned.album_id,
            external_album_id: owned.external_album_id,
            title: owned.title,
            same_release: owned.same_release,
            pressing_confirmed: owned.pressing_confirmed,
            copies_count: owned.copies_count,
            release_year: owned.release_year,
            country: owned.country,
            label: owned.label,
            catno: owned.catno,
            formats: owned.formats,
        }
    }
}

/// The body is validated before the id, a bare `int` that the collection lookup checks. The
/// Discogs enrichment of a new album comes with tranche 10: until then the nightly job does it.
pub async fn add_to_collection(
    State(state): State<AppState>,
    path: Result<PathInts<1>, ApiError>,
    request: MemberJson<AddToCollectionRequest>,
) -> Result<(SetCookies, Json<AddToCollectionResponse>), ApiError> {
    let MemberJson { session, body } = request;
    let PathInts([collection_id]) = path?;
    let collection_id = in_table(collection_id)?;
    let reference = DiscogsReference::from(body.reference);
    let choices = AlbumChoices {
        condition: body.album_data,
        pressing_confirmed: body.pressing_confirmed,
        add_copy: body.add_copy,
    };
    let added = state
        .external_references
        .add_to_collection(session.member.id, collection_id, &reference, &choices)
        .await?;
    // As in the Python endpoint, which reads its final is_new: an album already there is logged
    // as another copy, another copy as an add
    let what = if added.outcome == AddOutcome::AlreadyThere {
        "added another copy of"
    } else {
        "added"
    };
    activity!(
        session.member.username,
        "{what} {} {} to collection {} (#{collection_id})",
        reference.kind.name(),
        python_repr(&reference.title),
        python_repr(&added.collection_name)
    );
    if reference.kind == EntityKind::Album {
        crate::background::enrich_album(&state, reference.external_id.clone());
    }
    Ok((
        session.cookie,
        Json(AddToCollectionResponse::new(added, reference)),
    ))
}

/// `external_id` required and `master_id` optional, both Discogs ids
pub async fn owned_pressings(
    session: CurrentMember,
    State(state): State<AppState>,
    params: QueryParams,
) -> Result<(SetCookies, Json<Vec<OwnedPressingResponse>>), ApiError> {
    let external_id = params.required_text("external_id")?;
    let master_id = params.text("master_id");
    if !is_discogs_id(external_id) || master_id.is_some_and(|id| !is_discogs_id(id)) {
        return Err(ApiError::validation());
    }
    let owned = state
        .external_references
        .owned_pressings(session.member.id, external_id, master_id)
        .await?;
    Ok((
        session.cookie,
        Json(owned.into_iter().map(Into::into).collect()),
    ))
}

/// The body is validated before both ids, bare `int`s checked where Python reaches the database
pub async fn replace_pressing(
    State(state): State<AppState>,
    path: Result<PathInts<2>, ApiError>,
    request: MemberJson<ReplacePressingRequest>,
) -> Result<(SetCookies, Json<CollectionAlbumResponse>), ApiError> {
    let MemberJson { session, body } = request;
    let reference = DiscogsReference::from(body.reference);
    // The model validator of ReplacePressingRequest
    if reference.kind != EntityKind::Album {
        return Err(ApiError::value_error(
            &["body"],
            "Only an album has a pressing",
        ));
    }
    let PathInts([collection_id, album_id]) = path?;
    let pressing = state
        .collection_edits
        .replace_pressing(session.member.id, collection_id, album_id, &reference)
        .await?;
    crate::background::enrich_album(&state, reference.external_id);
    Ok((session.cookie, Json(pressing.into())))
}

/// The wish id is checked once the body is valid
pub async fn move_to_collection(
    State(state): State<AppState>,
    wish_id: LaterPathId,
    request: MemberJson<MoveToCollectionRequest>,
) -> Result<(SetCookies, Json<MoveToCollectionResponse>), ApiError> {
    let MemberJson { session, body } = request;
    let wish_id = wish_id.get()?;
    let moved = state
        .external_references
        .move_wish(
            session.member.id,
            wish_id,
            body.collection_id,
            body.pressing_confirmed,
        )
        .await?;
    activity!(
        session.member.username,
        "got {} {} from their wishlist, now in collection {} (#{})",
        moved.reference.kind.name(),
        moved.reference.external_id,
        python_repr(&moved.collection_name),
        moved.collection_id
    );
    if moved.reference.kind == EntityKind::Album {
        // Its Discogs metadata, if the album still waits for it
        crate::background::enrich_album(&state, moved.reference.external_id.clone());
    }
    Ok((session.cookie, Json(moved.into())))
}
