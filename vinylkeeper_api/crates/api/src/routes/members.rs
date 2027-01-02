//! The accounts in the admin panel: listed, disabled, enabled and deleted

use axum::Json;
use axum::extract::rejection::PathRejection;
use axum::extract::{Path, State};
use serde::Serialize;
use time::OffsetDateTime;
use vinylkeeper_application::member_admin::{ManagedMember, MemberPage, Podium, TopMembers};

use crate::cookies::SetCookies;
use crate::error::ApiError;
use crate::json::{serialize_datetime, serialize_optional_datetime};
use crate::query::QueryParams;
use crate::routes::blocks::{NoContent, no_content, path_uuid};
use crate::session::AdminMember;
use crate::state::AppState;

const DEFAULT_LIMIT: i64 = 10;
const MAX_LIMIT: i64 = 50;

#[derive(Serialize)]
pub struct ManagedMemberResponse {
    username: String,
    user_uuid: String,
    is_active: bool,
    is_admin: bool,
    collections_count: i64,
    public_collections_count: i64,
    #[serde(serialize_with = "serialize_datetime")]
    created_at: OffsetDateTime,
    #[serde(serialize_with = "serialize_optional_datetime")]
    last_seen_at: Option<OffsetDateTime>,
}

#[derive(Serialize)]
pub struct MemberPageResponse {
    items: Vec<ManagedMemberResponse>,
    total: i64,
    page: i64,
    limit: i64,
    total_pages: i64,
}

#[derive(Serialize)]
pub struct RankedMemberResponse {
    username: String,
    user_uuid: String,
    score: i64,
}

#[derive(Serialize)]
pub struct PodiumResponse {
    total: i64,
    members: Vec<RankedMemberResponse>,
}

#[derive(Serialize)]
pub struct TopMembersResponse {
    logins: PodiumResponse,
    albums: PodiumResponse,
    artists: PodiumResponse,
    spots: PodiumResponse,
}

impl From<Podium> for PodiumResponse {
    fn from(podium: Podium) -> Self {
        Self {
            total: podium.total,
            members: podium
                .members
                .into_iter()
                .map(|member| RankedMemberResponse {
                    username: member.username,
                    user_uuid: member.user_uuid,
                    score: member.score,
                })
                .collect(),
        }
    }
}

impl From<TopMembers> for TopMembersResponse {
    fn from(top: TopMembers) -> Self {
        Self {
            logins: top.logins.into(),
            albums: top.albums.into(),
            artists: top.artists.into(),
            spots: top.spots.into(),
        }
    }
}

impl From<ManagedMember> for ManagedMemberResponse {
    fn from(member: ManagedMember) -> Self {
        Self {
            username: member.username,
            user_uuid: member.user_uuid,
            is_active: member.is_active,
            is_admin: member.is_admin,
            collections_count: member.collections_count,
            public_collections_count: member.public_collections_count,
            created_at: member.created_at,
            last_seen_at: member.last_seen_at,
        }
    }
}

impl From<MemberPage> for MemberPageResponse {
    fn from(page: MemberPage) -> Self {
        Self {
            items: page.items.into_iter().map(Into::into).collect(),
            total: page.total,
            page: page.page,
            limit: page.limit,
            total_pages: page.total_pages,
        }
    }
}

/// `page` above 0, `limit` from 1 to 50 (10 by default), `q` a part of the username
pub async fn members(
    admin: AdminMember,
    State(state): State<AppState>,
    params: QueryParams,
) -> Result<(SetCookies, Json<MemberPageResponse>), ApiError> {
    let page = params.int_within("page", 1, 1..=i64::MAX)?;
    let limit = params.int_within("limit", DEFAULT_LIMIT, 1..=MAX_LIMIT)?;
    let search = params.text("q").unwrap_or_default().trim();
    let members = state.member_admin.members(search, page, limit).await?;
    Ok((admin.cookie, Json(members.into())))
}

pub async fn top(
    admin: AdminMember,
    State(state): State<AppState>,
) -> Result<(SetCookies, Json<TopMembersResponse>), ApiError> {
    Ok((admin.cookie, Json(state.member_admin.top().await?.into())))
}

pub async fn disable(
    admin: AdminMember,
    path: Result<Path<String>, PathRejection>,
    State(state): State<AppState>,
) -> Result<NoContent, ApiError> {
    let username = state
        .member_admin
        .set_active(&path_uuid(path)?, false)
        .await?;
    vinylkeeper_application::activity!(
        format!("admin {}", admin.member.username),
        "disabled the account of {username}"
    );
    Ok(no_content(admin.cookie))
}

pub async fn enable(
    admin: AdminMember,
    path: Result<Path<String>, PathRejection>,
    State(state): State<AppState>,
) -> Result<NoContent, ApiError> {
    let username = state
        .member_admin
        .set_active(&path_uuid(path)?, true)
        .await?;
    vinylkeeper_application::activity!(
        format!("admin {}", admin.member.username),
        "enabled the account of {username}"
    );
    Ok(no_content(admin.cookie))
}

pub async fn delete(
    admin: AdminMember,
    path: Result<Path<String>, PathRejection>,
    State(state): State<AppState>,
) -> Result<NoContent, ApiError> {
    let username = state.member_admin.delete(&path_uuid(path)?).await?;
    vinylkeeper_application::activity!(
        format!("admin {}", admin.member.username),
        "deleted the account of {username}"
    );
    Ok(no_content(admin.cookie))
}
