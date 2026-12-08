//! Reports by members: wrong information on Atlas spots (report_place in app/endpoints/atlas.py)
//! and abuse in public collections (report_collection in app/endpoints/collections.py). The
//! admin closes reports, corrects or removes a spot, makes a collection private (the report and
//! places routes of app/endpoints/admin.py). Schemas of app/schemas/*report_schema.py.

use std::collections::HashSet;

use axum::Json;
use axum::extract::State;
use axum::http::header::CONTENT_TYPE;
use axum::http::{HeaderName, StatusCode};
use serde::de::Error as _;
use serde::{Deserialize, Deserializer, Serialize};
use serde_json::Value;
use time::OffsetDateTime;
use vinylkeeper_application::collection_reports::{CollectionNotice, NewCollectionReport};
use vinylkeeper_application::place_reports::{NewPlaceReport, ReportNotice};
use vinylkeeper_application::reports::ReportPage;
use vinylkeeper_application::spots::SpotChanges;
use vinylkeeper_domain::moderation::ModeratedPlace;
use vinylkeeper_domain::reports::{
    CollectionReason, CollectionReport, PlaceIssue, PlaceReport, ReportStatus, ReportedCollection,
};
use vinylkeeper_domain::text::python_strip;

use vinylkeeper_domain::text::python_repr;

use crate::body::MemberJson;
use crate::cookies::SetCookies;
use crate::error::ApiError;
use crate::json::{serialize_datetime, serialize_optional_datetime};
use crate::path::{LaterPathId, PathId};
use crate::query::QueryParams;
use crate::routes::MessageResponse;
use crate::routes::spots::PlaceUpdateRequest;
use crate::session::AdminMember;
use crate::state::AppState;

/// REPORTS_DEFAULT_LIMIT and REPORTS_MAX_LIMIT
const DEFAULT_LIMIT: i64 = 20;
const MAX_LIMIT: i64 = 50;
const MAX_ISSUES: usize = 6;
const MAX_COMMENT: usize = 500;

/// PlaceReportCreate, extra="forbid"
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PlaceReportRequest {
    #[serde(deserialize_with = "issues")]
    issues: Vec<PlaceIssue>,
    #[serde(default, deserialize_with = "comment")]
    comment: Option<String>,
}

/// CollectionReportCreate, extra="forbid"
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CollectionReportRequest {
    #[serde(deserialize_with = "reason")]
    reason: CollectionReason,
    #[serde(default, deserialize_with = "comment")]
    comment: Option<String>,
}

/// One of the Literal values, exactly
fn reason<'de, D: Deserializer<'de>>(deserializer: D) -> Result<CollectionReason, D::Error> {
    Value::deserialize(deserializer)?
        .as_str()
        .and_then(CollectionReason::parse)
        .ok_or_else(|| D::Error::custom("offensive, spam or other"))
}

/// From one to six issues, counted before the duplicates are removed
fn issues<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Vec<PlaceIssue>, D::Error> {
    let Value::Array(values) = Value::deserialize(deserializer)? else {
        return Err(D::Error::custom("not a list"));
    };
    if values.is_empty() || values.len() > MAX_ISSUES {
        return Err(D::Error::custom("from 1 to 6 issues"));
    }
    let mut seen = HashSet::new();
    let mut issues = Vec::with_capacity(values.len());
    for value in values {
        let issue = value
            .as_str()
            .and_then(PlaceIssue::parse)
            .ok_or_else(|| D::Error::custom("unknown issue"))?;
        if seen.insert(issue) {
            issues.push(issue);
        }
    }
    Ok(issues)
}

/// At most 500 characters as sent, then stripped. A blank comment is no comment.
fn comment<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Option<String>, D::Error> {
    match Value::deserialize(deserializer)? {
        Value::Null => Ok(None),
        Value::String(text) if text.chars().count() <= MAX_COMMENT => {
            let stripped = python_strip(&text);
            Ok((!stripped.is_empty()).then(|| stripped.to_owned()))
        }
        _ => Err(D::Error::custom("not a string, or too long")),
    }
}

/// ReportedPlace: every field an admin can correct, texts as stored
#[derive(Serialize)]
pub struct ReportedPlaceResponse {
    id: i32,
    name: String,
    address: String,
    city: String,
    country: String,
    description: Option<String>,
    source_url: Option<String>,
    place_type_id: i32,
    place_type: String,
    is_valid: bool,
    is_moderated: bool,
    #[serde(serialize_with = "serialize_datetime")]
    updated_at: OffsetDateTime,
}

#[derive(Serialize)]
pub struct PlaceReportResponse {
    id: i32,
    place: ReportedPlaceResponse,
    issues: Vec<String>,
    comment: Option<String>,
    status: &'static str,
    reporter: Option<String>,
    #[serde(serialize_with = "serialize_datetime")]
    created_at: OffsetDateTime,
    #[serde(serialize_with = "serialize_optional_datetime")]
    resolved_at: Option<OffsetDateTime>,
}

#[derive(Serialize)]
pub struct ReportedCollectionResponse {
    id: i32,
    name: String,
    description: Option<String>,
    is_public: bool,
    owner: String,
}

#[derive(Serialize)]
pub struct CollectionReportResponse {
    id: i32,
    collection: ReportedCollectionResponse,
    reason: &'static str,
    comment: Option<String>,
    status: &'static str,
    reporter: Option<String>,
    #[serde(serialize_with = "serialize_datetime")]
    created_at: OffsetDateTime,
    #[serde(serialize_with = "serialize_optional_datetime")]
    resolved_at: Option<OffsetDateTime>,
}

/// PlaceReportListResponse and CollectionReportListResponse
#[derive(Serialize)]
pub struct ReportListResponse<T> {
    items: Vec<T>,
    total: i64,
    page: i64,
    limit: i64,
    open_count: i64,
}

impl From<ModeratedPlace> for ReportedPlaceResponse {
    fn from(place: ModeratedPlace) -> Self {
        Self {
            id: place.id,
            name: place.name,
            address: place.address,
            city: place.city,
            country: place.country,
            description: place.description,
            source_url: place.source_url,
            place_type_id: place.place_type.id,
            place_type: place.place_type.name,
            is_valid: place.is_valid,
            is_moderated: place.is_moderated,
            updated_at: place.updated_at,
        }
    }
}

impl From<PlaceReport> for PlaceReportResponse {
    fn from(report: PlaceReport) -> Self {
        Self {
            id: report.id,
            place: report.place.into(),
            issues: report.issues,
            comment: report.comment,
            status: report.status.as_str(),
            reporter: report.reporter,
            created_at: report.created_at,
            resolved_at: report.resolved_at,
        }
    }
}

impl From<ReportedCollection> for ReportedCollectionResponse {
    fn from(collection: ReportedCollection) -> Self {
        Self {
            id: collection.id,
            name: collection.name,
            description: collection.description,
            is_public: collection.is_public,
            owner: collection.owner,
        }
    }
}

impl From<CollectionReport> for CollectionReportResponse {
    fn from(report: CollectionReport) -> Self {
        Self {
            id: report.id,
            collection: report.collection.into(),
            reason: report.reason.as_str(),
            comment: report.comment,
            status: report.status.as_str(),
            reporter: report.reporter,
            created_at: report.created_at,
            resolved_at: report.resolved_at,
        }
    }
}

impl<R, T: From<R>> From<ReportPage<R>> for ReportListResponse<T> {
    fn from(page: ReportPage<R>) -> Self {
        Self {
            items: page.items.into_iter().map(Into::into).collect(),
            total: page.total,
            page: page.page,
            limit: page.limit,
            open_count: page.open_count,
        }
    }
}

/// The admins are told after the response
pub async fn report_place(
    State(state): State<AppState>,
    place_id: LaterPathId,
    request: MemberJson<PlaceReportRequest>,
) -> Result<(StatusCode, SetCookies, Json<MessageResponse>), ApiError> {
    let MemberJson { session, body } = request;
    let place_id = place_id.get()?;
    let report = NewPlaceReport {
        issues: body.issues,
        comment: body.comment,
    };
    let notice = state
        .place_reports
        .report(&session.member, place_id, &report)
        .await?;
    let issues: Vec<&str> = report.issues.iter().map(|issue| issue.as_str()).collect();
    vinylkeeper_application::activity!(
        session.member.username,
        "reported Atlas spot #{place_id} {} ({})",
        python_repr(&notice.place_name),
        issues.join(", ")
    );
    notify_admin(&state, notice);
    let response = MessageResponse::new("Thanks, an admin will check this spot.");
    Ok((StatusCode::CREATED, session.cookie, Json(response)))
}

/// After the response: a slow or failing SMTP never delays the member
fn notify_admin(state: &AppState, notice: ReportNotice) {
    let reports = state.place_reports.clone();
    tokio::spawn(async move { reports.notify_admin(&notice).await });
}

/// `status` among open, resolved, dismissed and all (open by default), `page` above 0, `limit`
/// from 1 to 50
fn listing(params: &QueryParams) -> Result<(Option<ReportStatus>, i64, i64), ApiError> {
    let status = match params.text("status") {
        None => Some(ReportStatus::Open),
        Some("all") => None,
        Some(name) => Some(ReportStatus::parse(name).ok_or_else(ApiError::validation)?),
    };
    let page = params.int_within("page", 1, 1..=i64::MAX)?;
    let limit = params.int_within("limit", DEFAULT_LIMIT, 1..=MAX_LIMIT)?;
    Ok((status, page, limit))
}

pub async fn place_reports(
    admin: AdminMember,
    State(state): State<AppState>,
    params: QueryParams,
) -> Result<(SetCookies, Json<ReportListResponse<PlaceReportResponse>>), ApiError> {
    let (status, page, limit) = listing(&params)?;
    let reports = state
        .place_reports
        .reports()
        .page(status, page, limit)
        .await?;
    Ok((admin.cookie, Json(reports.into())))
}

pub async fn resolve_place_report(
    admin: AdminMember,
    PathId(id): PathId,
    State(state): State<AppState>,
) -> Result<(SetCookies, Json<PlaceReportResponse>), ApiError> {
    let report = state
        .place_reports
        .reports()
        .resolve(id, admin.member.id)
        .await?;
    vinylkeeper_application::activity!(
        format!("admin {}", admin.member.username),
        "resolved the reports of Atlas spot #{} {}",
        report.place.id,
        python_repr(&report.place.name)
    );
    Ok((admin.cookie, Json(report.into())))
}

pub async fn dismiss_place_report(
    admin: AdminMember,
    PathId(id): PathId,
    State(state): State<AppState>,
) -> Result<(SetCookies, Json<PlaceReportResponse>), ApiError> {
    let report = state
        .place_reports
        .reports()
        .dismiss(id, admin.member.id)
        .await?;
    vinylkeeper_application::activity!(
        format!("admin {}", admin.member.username),
        "dismissed report #{id} on Atlas spot #{}",
        report.place.id
    );
    Ok((admin.cookie, Json(report.into())))
}

/// Published at once, without moderation. The body is checked before the id, as FastAPI does.
pub async fn correct_place(
    State(state): State<AppState>,
    place_id: LaterPathId,
    request: MemberJson<PlaceUpdateRequest, AdminMember>,
) -> Result<(SetCookies, Json<ReportedPlaceResponse>), ApiError> {
    let MemberJson { session, body } = request;
    if !body.has_a_value() {
        return Err(ApiError::validation());
    }
    let place_id = place_id.get()?;
    let (place, fields) = state
        .place_reports
        .correct(place_id, SpotChanges::from(body))
        .await?;
    vinylkeeper_application::activity!(
        format!("admin {}", session.member.username),
        "corrected Atlas spot #{place_id} ({})",
        fields.join(", ")
    );
    Ok((session.cookie, Json(place.into())))
}

/// A permanently closed spot leaves the map; its open reports are resolved
pub async fn remove_place(
    admin: AdminMember,
    PathId(place_id): PathId,
    State(state): State<AppState>,
) -> Result<(StatusCode, SetCookies, [(HeaderName, &'static str); 1]), ApiError> {
    state
        .place_reports
        .remove(place_id, admin.member.id)
        .await?;
    vinylkeeper_application::activity!(
        format!("admin {}", admin.member.username),
        "removed Atlas spot #{place_id} from the map"
    );
    let content_type = [(CONTENT_TYPE, "application/json")];
    Ok((StatusCode::NO_CONTENT, admin.cookie, content_type))
}

/// The admins are told after the response
pub async fn report_collection(
    State(state): State<AppState>,
    collection_id: LaterPathId,
    request: MemberJson<CollectionReportRequest>,
) -> Result<(StatusCode, SetCookies, Json<MessageResponse>), ApiError> {
    let MemberJson { session, body } = request;
    let collection_id = collection_id.get()?;
    let report = NewCollectionReport {
        reason: body.reason,
        comment: body.comment,
    };
    let notice = state
        .collection_reports
        .report(&session.member, collection_id, &report)
        .await?;
    vinylkeeper_application::activity!(
        session.member.username,
        "reported collection #{collection_id} {} ({})",
        python_repr(&notice.collection_name),
        report.reason.as_str()
    );
    notify_collection_admin(&state, notice);
    let response = MessageResponse::new("Thanks, an admin will check this collection.");
    Ok((StatusCode::CREATED, session.cookie, Json(response)))
}

fn notify_collection_admin(state: &AppState, notice: CollectionNotice) {
    let reports = state.collection_reports.clone();
    tokio::spawn(async move { reports.notify_admin(&notice).await });
}

pub async fn collection_reports(
    admin: AdminMember,
    State(state): State<AppState>,
    params: QueryParams,
) -> Result<
    (
        SetCookies,
        Json<ReportListResponse<CollectionReportResponse>>,
    ),
    ApiError,
> {
    let (status, page, limit) = listing(&params)?;
    let reports = state
        .collection_reports
        .reports()
        .page(status, page, limit)
        .await?;
    Ok((admin.cookie, Json(reports.into())))
}

pub async fn resolve_collection_report(
    admin: AdminMember,
    PathId(id): PathId,
    State(state): State<AppState>,
) -> Result<(SetCookies, Json<CollectionReportResponse>), ApiError> {
    let report = state
        .collection_reports
        .reports()
        .resolve(id, admin.member.id)
        .await?;
    vinylkeeper_application::activity!(
        format!("admin {}", admin.member.username),
        "resolved the reports of collection #{} {}",
        report.collection.id,
        python_repr(&report.collection.name)
    );
    Ok((admin.cookie, Json(report.into())))
}

pub async fn dismiss_collection_report(
    admin: AdminMember,
    PathId(id): PathId,
    State(state): State<AppState>,
) -> Result<(SetCookies, Json<CollectionReportResponse>), ApiError> {
    let report = state
        .collection_reports
        .reports()
        .dismiss(id, admin.member.id)
        .await?;
    vinylkeeper_application::activity!(
        format!("admin {}", admin.member.username),
        "dismissed report #{id} on collection #{}",
        report.collection.id
    );
    Ok((admin.cookie, Json(report.into())))
}

/// The abuse is real: the collection becomes private, its open reports are resolved
pub async fn make_reported_collection_private(
    admin: AdminMember,
    PathId(id): PathId,
    State(state): State<AppState>,
) -> Result<(SetCookies, Json<CollectionReportResponse>), ApiError> {
    let report = state
        .collection_reports
        .make_private(id, admin.member.id)
        .await?;
    vinylkeeper_application::activity!(
        format!("admin {}", admin.member.username),
        "made reported collection #{} private (report #{id})",
        report.collection.id
    );
    Ok((admin.cookie, Json(report.into())))
}
