//! /api/discogs-import (app/endpoints/discogs_import.py): the connection of a Discogs account
//! with OAuth, then the import of its collection and wantlist. The native app is told apart by
//! its Bearer header.

use axum::Json;
use axum::extract::State;
use axum::http::header::LOCATION;
use axum::http::{HeaderMap, HeaderValue, StatusCode};
use axum::response::{IntoResponse, Response};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use time::OffsetDateTime;
use vinylkeeper_application::discogs_import::{ImportJob, ImportPreview};
use vinylkeeper_application::discogs_oauth::{ConnectionStatus, OAuthFailure};
use vinylkeeper_application::error::AppError;
use vinylkeeper_domain::text::quote_plus;

use crate::background;
use crate::body::{MemberJson, MemberOptionalJson};
use crate::cookies::SetCookies;
use crate::error::ApiError;
use crate::fields::{boolean, field, optional_id};
use crate::json::{serialize_datetime, serialize_optional_datetime};
use crate::logging::set_actor;
use crate::query::QueryParams;
use crate::routes::auth::refresh_token;
use crate::session::{CurrentMember, bearer_token};
use crate::state::AppState;

/// Where Discogs sends the member back to, once the connection is made or refused
const FRONTEND_RETURN_PATH: &str = "/collections";
/// max_length of the callback's query parameters
const CALLBACK_PARAM_MAX: usize = 255;

/// DiscogsConnectionStatus
#[derive(Serialize)]
pub struct ConnectionStatusResponse {
    available: bool,
    connected: bool,
    discogs_username: Option<String>,
    #[serde(serialize_with = "serialize_optional_datetime")]
    connected_at: Option<OffsetDateTime>,
}

impl From<ConnectionStatus> for ConnectionStatusResponse {
    fn from(status: ConnectionStatus) -> Self {
        Self {
            available: status.available,
            connected: status.connected,
            discogs_username: status.discogs_username,
            connected_at: status.connected_at,
        }
    }
}

/// DiscogsAuthorizeResponse
#[derive(Serialize)]
pub struct AuthorizeResponse {
    authorize_url: String,
}

#[derive(Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
enum Platform {
    Android,
    Ios,
}

/// DiscogsConnectRequest
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ConnectRequest {
    #[serde(default)]
    platform: Option<Platform>,
}

field!(oauth_value -> String, |value| stripped_text(value));

/// DiscogsOAuthComplete: str_strip_whitespace, then 1 to 255 characters
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CompleteRequest {
    #[serde(deserialize_with = "oauth_value")]
    oauth_token: String,
    #[serde(deserialize_with = "oauth_value")]
    oauth_verifier: String,
}

fn stripped_text(value: Value) -> Result<String, &'static str> {
    let Value::String(text) = value else {
        return Err("not a string");
    };
    let stripped = text.trim();
    let length = stripped.chars().count();
    if length == 0 || length > CALLBACK_PARAM_MAX {
        return Err("bad length");
    }
    Ok(stripped.to_owned())
}

/// The Discogs account the member connected, if any. No token ever leaves the server.
pub async fn connection(
    session: CurrentMember,
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<(SetCookies, Json<ConnectionStatusResponse>), ApiError> {
    let native = bearer_token(&headers).is_some();
    let status = state
        .discogs_oauth
        .status(session.member.id, native)
        .await?;
    Ok((session.cookie, Json(status.into())))
}

/// Starts the connection: the front end sends the member to the Discogs page returned. The
/// native app gets Discogs to send the member back to its own App Link; the iOS app says so.
pub async fn connect(
    State(state): State<AppState>,
    headers: HeaderMap,
    request: MemberOptionalJson<ConnectRequest>,
) -> Result<(SetCookies, Json<AuthorizeResponse>), ApiError> {
    let native = bearer_token(&headers).is_some();
    let ios = native
        && request
            .body
            .is_some_and(|body| body.platform == Some(Platform::Ios));
    let authorize_url = state
        .discogs_oauth
        .start(&request.session.member, native, ios)
        .await?;
    Ok((
        request.session.cookie,
        Json(AuthorizeResponse { authorize_url }),
    ))
}

/// The app is back from Discogs through its App Link and finishes with its own session: the
/// authorization must have been started by this very member. A token works once only.
pub async fn complete(
    State(state): State<AppState>,
    headers: HeaderMap,
    request: MemberJson<CompleteRequest>,
) -> Result<(SetCookies, Json<ConnectionStatusResponse>), ApiError> {
    let MemberJson { session, body } = request;
    state
        .discogs_oauth
        .complete(
            &body.oauth_token,
            &body.oauth_verifier,
            Some(session.member.id),
        )
        .await
        .map_err(|failure| match failure {
            OAuthFailure::Unexpected(error) => error,
            OAuthFailure::Unavailable => AppError::ExternalService {
                message: "Discogs is not answering, please try again later".to_owned(),
                details: [("reason".to_owned(), Value::from(failure.reason()))]
                    .into_iter()
                    .collect(),
            },
            // An expired or refused authorization is a normal outcome
            OAuthFailure::Refused | OAuthFailure::Expired | OAuthFailure::Session => {
                AppError::DiscogsNotCompleted {
                    reason: failure.reason(),
                }
            }
        })?;
    let native = bearer_token(&headers).is_some();
    let status = state
        .discogs_oauth
        .status(session.member.id, native)
        .await?;
    Ok((session.cookie, Json(status.into())))
}

/// Discogs sends the member back here, a GET navigation from discogs.com: the session cookies
/// come with it. The pending request tells which member asked, and it is completed only for
/// that member's browser. Always a 303 to the app, the outcome in the query.
pub async fn callback(
    State(state): State<AppState>,
    headers: HeaderMap,
    params: QueryParams,
) -> Result<Response, ApiError> {
    let param = |name: &str| -> Result<Option<String>, ApiError> {
        match params.text(name) {
            Some(value) if value.chars().count() > CALLBACK_PARAM_MAX => {
                Err(ApiError::validation())
            }
            value => Ok(value.filter(|value| !value.is_empty()).map(str::to_owned)),
        }
    };
    let (token, verifier, denied) = (
        param("oauth_token")?,
        param("oauth_verifier")?,
        param("denied")?,
    );
    let outcome = if let Some(denied) = denied {
        state.discogs_oauth.forget_request(&denied).await?;
        "denied"
    } else if let (Some(token), Some(verifier)) = (token, verifier) {
        let completed = match browser_member(&state, &headers).await {
            Ok(member) => {
                state
                    .discogs_oauth
                    .complete(&token, &verifier, member)
                    .await
            }
            Err(error) => Err(OAuthFailure::Unexpected(error)),
        };
        match completed {
            Ok(_) => "connected",
            Err(OAuthFailure::Unexpected(error)) => {
                tracing::error!("Discogs OAuth callback failed: {error}");
                "error"
            }
            Err(failure) => failure.reason(),
        }
    } else {
        "error"
    };
    let location = format!(
        "{}{FRONTEND_RETURN_PATH}?discogs={}",
        state.frontend_url.trim_end_matches('/'),
        quote_plus(outcome)
    );
    let location = HeaderValue::try_from(location).map_err(ApiError::unhandled)?;
    Ok((StatusCode::SEE_OTHER, [(LOCATION, location)]).into_response())
}

/// The member logged in on this browser, or None. Read from the refresh token: after a stay on
/// Discogs the access token has often expired, the session has not. Only a failure of the
/// database is an error.
async fn browser_member(state: &AppState, headers: &HeaderMap) -> Result<Option<i32>, AppError> {
    let (bearer, from_cookie) = refresh_token(headers);
    let Some(token) = bearer.or(from_cookie) else {
        return Ok(None);
    };
    let Ok(claims) = state.sessions.verify(&token) else {
        return Ok(None);
    };
    let found = state.sessions.find(&claims).await?;
    if let Some(member) = &found {
        set_actor(&member.username);
    }
    match state
        .sessions
        .member(found, &claims, OffsetDateTime::now_utc())
        .await
    {
        Ok(member) => Ok(Some(member.id)),
        Err(error @ AppError::Unexpected(_)) => Err(error),
        Err(_) => Ok(None),
    }
}

/// Deletes the member's Discogs tokens. Discogs has no revocation endpoint: the member may also
/// remove VinylKeeper from the applications of their Discogs account. A bare 204, without the
/// CSRF cookie, as FastAPI sends the Response returned.
pub async fn disconnect(
    session: CurrentMember,
    State(state): State<AppState>,
) -> Result<StatusCode, ApiError> {
    state.discogs_oauth.disconnect(&session.member).await?;
    Ok(StatusCode::NO_CONTENT)
}

/// DiscogsImportPreview
#[derive(Serialize)]
pub struct PreviewResponse {
    discogs_username: String,
    items_total: i64,
    wantlist_items_total: Option<i64>,
    wantlist_private: bool,
}

impl From<ImportPreview> for PreviewResponse {
    fn from(preview: ImportPreview) -> Self {
        Self {
            discogs_username: preview.discogs_username,
            items_total: preview.items_total,
            wantlist_items_total: preview.wantlist_items_total,
            wantlist_private: preview.wantlist_private,
        }
    }
}

field!(target_collection -> Option<i64>, |value| optional_id(value));
field!(flag -> bool, |value| boolean(value));

/// DiscogsImportCreate
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ImportRequest {
    #[serde(default, deserialize_with = "target_collection")]
    collection_id: Option<i64>,
    #[serde(default, deserialize_with = "flag")]
    save_copy: bool,
    #[serde(default, deserialize_with = "flag")]
    include_wantlist: bool,
}

/// DiscogsImportResponse
#[derive(Serialize)]
pub struct ImportResponse {
    id: i32,
    collection_id: Option<i32>,
    discogs_username: String,
    created_collection: bool,
    saved_copy_collection_id: Option<i32>,
    saved_copy_name: Option<String>,
    status: String,
    pages_total: i32,
    pages_done: i32,
    items_total: i32,
    vinyl_found: i32,
    other_formats: i32,
    added: i32,
    copies_added: i32,
    already_in_collection: i32,
    other_pressings: i32,
    in_other_collections: i32,
    include_wantlist: bool,
    phase: String,
    wantlist_items_total: i32,
    wantlist_vinyl_found: i32,
    wantlist_other_formats: i32,
    wantlist_added: i32,
    wantlist_already_in_wishlist: i32,
    wantlist_owned: i32,
    wantlist_other_pressings_owned: i32,
    wantlist_error: Option<String>,
    error_message: Option<String>,
    #[serde(serialize_with = "serialize_datetime")]
    created_at: OffsetDateTime,
    #[serde(serialize_with = "serialize_optional_datetime")]
    finished_at: Option<OffsetDateTime>,
}

impl From<ImportJob> for ImportResponse {
    fn from(job: ImportJob) -> Self {
        Self {
            id: job.id,
            collection_id: job.collection_id,
            discogs_username: job.discogs_username,
            created_collection: job.created_collection,
            saved_copy_collection_id: job.saved_copy_collection_id,
            saved_copy_name: job.saved_copy_name,
            status: job.status,
            pages_total: job.pages_total,
            pages_done: job.pages_done,
            items_total: job.items_total,
            vinyl_found: job.vinyl_found,
            other_formats: job.other_formats,
            added: job.added,
            copies_added: job.copies_added,
            already_in_collection: job.already_in_collection,
            other_pressings: job.other_pressings,
            in_other_collections: job.in_other_collections,
            include_wantlist: job.include_wantlist,
            phase: job.phase,
            wantlist_items_total: job.wantlist_items_total,
            wantlist_vinyl_found: job.wantlist_vinyl_found,
            wantlist_other_formats: job.wantlist_other_formats,
            wantlist_added: job.wantlist_added,
            wantlist_already_in_wishlist: job.wantlist_already_in_wishlist,
            wantlist_owned: job.wantlist_owned,
            wantlist_other_pressings_owned: job.wantlist_other_pressings_owned,
            wantlist_error: job.wantlist_error,
            error_message: job.error_message,
            created_at: job.created_at,
            finished_at: job.finished_at,
        }
    }
}

/// Size of the connected Discogs collection and of its wantlist, before importing. Two requests.
pub async fn preview(
    session: CurrentMember,
    State(state): State<AppState>,
) -> Result<(SetCookies, Json<PreviewResponse>), ApiError> {
    let preview = state.discogs_imports.preview(session.member.id).await?;
    Ok((session.cookie, Json(preview.into())))
}

/// Queues the import of the connected Discogs account: it runs after the response, its
/// progress is read on GET /latest
pub async fn start(
    State(state): State<AppState>,
    request: MemberJson<ImportRequest>,
) -> Result<(StatusCode, SetCookies, Json<ImportResponse>), ApiError> {
    let MemberJson { session, body } = request;
    let job = state
        .discogs_imports
        .create(
            session.member.id,
            body.collection_id,
            body.save_copy,
            body.include_wantlist,
        )
        .await?;
    background::discogs_imports(&state);
    Ok((StatusCode::ACCEPTED, session.cookie, Json(job.into())))
}

/// The latest import of the member, null if none, polled while it runs
pub async fn latest(
    session: CurrentMember,
    State(state): State<AppState>,
) -> Result<(SetCookies, Json<Option<ImportResponse>>), ApiError> {
    let (job, stalled) = state.discogs_imports.latest(session.member.id).await?;
    if stalled {
        // Left by a stopped worker: resumed, records already imported are not added twice
        background::discogs_imports(&state);
    }
    Ok((session.cookie, Json(job.map(ImportResponse::from))))
}
