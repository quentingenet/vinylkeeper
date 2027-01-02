//! The members a member blocked, from the settings and the menu of a collection, and the latest
//! blocks for the admin panel

use axum::Json;
use axum::extract::rejection::PathRejection;
use axum::extract::{Path, State};
use axum::http::header::CONTENT_TYPE;
use axum::http::{HeaderName, StatusCode};
use serde::Serialize;
use time::OffsetDateTime;
use uuid::Uuid;
use vinylkeeper_application::blocks::{BlockedMember, MemberBlock};

use crate::cookies::SetCookies;
use crate::error::ApiError;
use crate::json::serialize_datetime;
use crate::session::{AdminMember, CurrentMember};
use crate::state::AppState;

#[derive(Serialize)]
pub struct BlockedMemberResponse {
    username: String,
    user_uuid: String,
    #[serde(serialize_with = "serialize_datetime")]
    blocked_at: OffsetDateTime,
}

#[derive(Serialize)]
pub struct MemberBlockResponse {
    blocker_username: String,
    blocked_username: String,
    #[serde(serialize_with = "serialize_datetime")]
    blocked_at: OffsetDateTime,
}

impl From<BlockedMember> for BlockedMemberResponse {
    fn from(member: BlockedMember) -> Self {
        Self {
            username: member.username,
            user_uuid: member.user_uuid,
            blocked_at: member.blocked_at,
        }
    }
}

impl From<MemberBlock> for MemberBlockResponse {
    fn from(block: MemberBlock) -> Self {
        Self {
            blocker_username: block.blocker_username,
            blocked_username: block.blocked_username,
            blocked_at: block.blocked_at,
        }
    }
}

pub(crate) type NoContent = (StatusCode, SetCookies, [(HeaderName, &'static str); 1]);

pub(crate) fn no_content(cookie: SetCookies) -> NoContent {
    (
        StatusCode::NO_CONTENT,
        cookie,
        [(CONTENT_TYPE, "application/json")],
    )
}

/// The UUID of the path, in its hyphenated form as the users table gives it
pub(crate) fn path_uuid(path: Result<Path<String>, PathRejection>) -> Result<String, ApiError> {
    let Ok(Path(text)) = path else {
        return Err(ApiError::validation());
    };
    member_uuid(&text)
}

fn member_uuid(text: &str) -> Result<String, ApiError> {
    Uuid::parse_str(text)
        .map(|uuid| uuid.hyphenated().to_string())
        .map_err(|_| ApiError::validation())
}

pub async fn blocked_members(
    session: CurrentMember,
    State(state): State<AppState>,
) -> Result<(SetCookies, Json<Vec<BlockedMemberResponse>>), ApiError> {
    let members = state.blocks.blocked_by(session.member.id).await?;
    Ok((
        session.cookie,
        Json(members.into_iter().map(Into::into).collect()),
    ))
}

pub async fn block(
    session: CurrentMember,
    path: Result<Path<String>, PathRejection>,
    State(state): State<AppState>,
) -> Result<NoContent, ApiError> {
    let user_uuid = path_uuid(path)?;
    state.blocks.block(session.member.id, &user_uuid).await?;
    vinylkeeper_application::activity!(session.member.username, "blocked a member");
    Ok(no_content(session.cookie))
}

pub async fn unblock(
    session: CurrentMember,
    path: Result<Path<String>, PathRejection>,
    State(state): State<AppState>,
) -> Result<NoContent, ApiError> {
    let user_uuid = path_uuid(path)?;
    state.blocks.unblock(session.member.id, &user_uuid).await?;
    vinylkeeper_application::activity!(session.member.username, "unblocked a member");
    Ok(no_content(session.cookie))
}

pub async fn latest_blocks(
    admin: AdminMember,
    State(state): State<AppState>,
) -> Result<(SetCookies, Json<Vec<MemberBlockResponse>>), ApiError> {
    let blocks = state.blocks.latest().await?;
    Ok((
        admin.cookie,
        Json(blocks.into_iter().map(Into::into).collect()),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_member_is_named_by_a_uuid_only() {
        assert_eq!(
            member_uuid("A0000000-0000-4000-8000-000000000001").unwrap(),
            "a0000000-0000-4000-8000-000000000001"
        );
        assert!(member_uuid("12").is_err());
    }
}
