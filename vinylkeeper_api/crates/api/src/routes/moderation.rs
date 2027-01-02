//! Moderation of the Atlas by the admins (the moderation routes of app/endpoints/admin.py,
//! schemas of app/schemas/moderation_request_schema.py)

use axum::Json;
use axum::extract::State;
use serde::Serialize;
use time::OffsetDateTime;
use vinylkeeper_application::moderation::RequestPage;
use vinylkeeper_domain::moderation::{
    Decision, ModeratedPlace, ModerationRequest, ModerationStats,
};
use vinylkeeper_domain::reports::{ReportCounts, ReportStats};

use vinylkeeper_domain::text::python_repr;

use crate::cookies::SetCookies;
use crate::error::ApiError;
use crate::json::serialize_datetime;
use crate::path::PathId;
use crate::query::QueryParams;
use crate::routes::atlas::PlaceTypeResponse;
use crate::session::AdminMember;
use crate::state::AppState;

/// MODERATION_DEFAULT_LIMIT and MODERATION_MAX_LIMIT
const DEFAULT_LIMIT: i64 = 10;
const MAX_LIMIT: i64 = 100;

/// ModerationRequestResponse. user_id is left out: members are shown by user_uuid.
#[derive(Serialize)]
pub struct ModerationRequestResponse {
    place_id: i32,
    status_id: i32,
    id: i32,
    #[serde(serialize_with = "serialize_datetime")]
    created_at: OffsetDateTime,
    #[serde(serialize_with = "serialize_datetime")]
    submitted_at: OffsetDateTime,
    place: PlaceMiniResponse,
    user: UserMiniResponse,
    status: ModerationStatusResponse,
}

/// PlaceMiniResponse: texts as stored, untrimmed
#[derive(Serialize)]
pub struct PlaceMiniResponse {
    id: i32,
    name: String,
    city: String,
    country: String,
    description: Option<String>,
    address: String,
    source_url: Option<String>,
    place_type_id: i32,
    place_type: PlaceTypeResponse,
    is_moderated: bool,
    is_valid: bool,
    #[serde(serialize_with = "serialize_datetime")]
    updated_at: OffsetDateTime,
}

#[derive(Serialize)]
pub struct UserMiniResponse {
    username: String,
    user_uuid: String,
}

#[derive(Serialize)]
pub struct ModerationStatusResponse {
    id: i32,
    name: String,
}

/// PaginatedModerationRequestResponse, and with the counts ModerationRequestListResponse
#[derive(Serialize)]
pub struct RequestPageResponse {
    items: Vec<ModerationRequestResponse>,
    total: i64,
    page: i64,
    limit: i64,
    total_pages: i64,
    #[serde(flatten, skip_serializing_if = "Option::is_none")]
    counts: Option<StatusCounts>,
}

#[derive(Serialize)]
pub struct StatusCounts {
    pending_count: i64,
    approved_count: i64,
    rejected_count: i64,
}

#[derive(Serialize)]
pub struct ReportCountsResponse {
    total: i64,
    open: i64,
    resolved: i64,
    dismissed: i64,
}

/// ModerationStatsResponse, with the counts of the members' reports, which Python did not have
#[derive(Serialize)]
pub struct ModerationStatsResponse {
    total: i64,
    pending: i64,
    approved: i64,
    rejected: i64,
    place_reports: ReportCountsResponse,
    collection_reports: ReportCountsResponse,
}

impl From<ModeratedPlace> for PlaceMiniResponse {
    fn from(place: ModeratedPlace) -> Self {
        Self {
            id: place.id,
            name: place.name,
            city: place.city,
            country: place.country,
            description: place.description,
            address: place.address,
            source_url: place.source_url,
            place_type_id: place.place_type.id,
            place_type: place.place_type.into(),
            is_moderated: place.is_moderated,
            is_valid: place.is_valid,
            updated_at: place.updated_at,
        }
    }
}

impl From<ModerationRequest> for ModerationRequestResponse {
    fn from(request: ModerationRequest) -> Self {
        Self {
            place_id: request.place.id,
            status_id: request.status.id,
            id: request.id,
            created_at: request.created_at,
            submitted_at: request.submitted_at,
            place: request.place.into(),
            user: UserMiniResponse {
                username: request.requester.username,
                user_uuid: request.requester.user_uuid,
            },
            status: ModerationStatusResponse {
                id: request.status.id,
                name: request.status.name,
            },
        }
    }
}

impl From<ReportCounts> for ReportCountsResponse {
    fn from(counts: ReportCounts) -> Self {
        Self {
            total: counts.total,
            open: counts.open,
            resolved: counts.resolved,
            dismissed: counts.dismissed,
        }
    }
}

impl From<(ModerationStats, ReportStats)> for ModerationStatsResponse {
    fn from((stats, reports): (ModerationStats, ReportStats)) -> Self {
        Self {
            total: stats.total,
            pending: stats.pending,
            approved: stats.approved,
            rejected: stats.rejected,
            place_reports: reports.places.into(),
            collection_reports: reports.collections.into(),
        }
    }
}

impl RequestPageResponse {
    fn new(page: RequestPage, counts: Option<StatusCounts>) -> Self {
        Self {
            items: page.items.into_iter().map(Into::into).collect(),
            total: page.total,
            page: page.page,
            limit: page.limit,
            total_pages: page.total_pages,
            counts,
        }
    }
}

/// `page` above 0, `limit` from 1 to 100
fn paging(params: &QueryParams) -> Result<(i64, i64), ApiError> {
    let page = params.int_within("page", 1, 1..=i64::MAX)?;
    let limit = params.int_within("limit", DEFAULT_LIMIT, 1..=MAX_LIMIT)?;
    Ok((page, limit))
}

/// "#12 'Sofa Records'" for the activity log
fn spot(request: &ModerationRequest) -> String {
    format!("#{} {}", request.place.id, python_repr(&request.place.name))
}

pub async fn all_requests(
    admin: AdminMember,
    State(state): State<AppState>,
    params: QueryParams,
) -> Result<(SetCookies, Json<RequestPageResponse>), ApiError> {
    let (page, limit) = paging(&params)?;
    let (requests, stats) = state.moderation.all(page, limit).await?;
    let counts = StatusCounts {
        pending_count: stats.pending,
        approved_count: stats.approved,
        rejected_count: stats.rejected,
    };
    let response = RequestPageResponse::new(requests, Some(counts));
    Ok((admin.cookie, Json(response)))
}

pub async fn pending_requests(
    admin: AdminMember,
    State(state): State<AppState>,
    params: QueryParams,
) -> Result<(SetCookies, Json<RequestPageResponse>), ApiError> {
    let (page, limit) = paging(&params)?;
    let requests = state.moderation.pending(page, limit).await?;
    Ok((admin.cookie, Json(RequestPageResponse::new(requests, None))))
}

pub async fn request(
    admin: AdminMember,
    PathId(id): PathId,
    State(state): State<AppState>,
) -> Result<(SetCookies, Json<ModerationRequestResponse>), ApiError> {
    let request = state.moderation.request(id).await?;
    Ok((admin.cookie, Json(request.into())))
}

pub async fn approve(
    admin: AdminMember,
    PathId(id): PathId,
    State(state): State<AppState>,
) -> Result<(SetCookies, Json<ModerationRequestResponse>), ApiError> {
    let (request, approval) = state.moderation.decide(id, Decision::Approve).await?;
    vinylkeeper_application::activity!(
        format!("admin {}", admin.member.username),
        "approved Atlas spot {} (now on the map)",
        spot(&request)
    );
    // After the response: a slow or failing SMTP never delays the admin
    if let Some(approval) = approval {
        let moderation = state.moderation.clone();
        tokio::spawn(async move { moderation.notify_approval(&approval).await });
    }
    Ok((admin.cookie, Json(request.into())))
}

pub async fn reject(
    admin: AdminMember,
    PathId(id): PathId,
    State(state): State<AppState>,
) -> Result<(SetCookies, Json<ModerationRequestResponse>), ApiError> {
    let (request, _) = state.moderation.decide(id, Decision::Reject).await?;
    vinylkeeper_application::activity!(
        format!("admin {}", admin.member.username),
        "rejected Atlas spot {}",
        spot(&request)
    );
    Ok((admin.cookie, Json(request.into())))
}

pub async fn stats(
    admin: AdminMember,
    State(state): State<AppState>,
) -> Result<(SetCookies, Json<ModerationStatsResponse>), ApiError> {
    let stats = state.moderation.stats().await?;
    Ok((admin.cookie, Json(stats.into())))
}
