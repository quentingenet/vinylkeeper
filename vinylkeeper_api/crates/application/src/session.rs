//! Sessions of the refresh token (app/services/session_service.py and get_refresh_user).
//!
//! Every login opens a session (a browser, the Android app). Its refresh token carries the
//! session id (`sid`) and a random `jti` that only the latest renewal knows. A refresh with the
//! current jti renews it. A refresh with the jti just before it, within GRACE_PERIOD, is a lost
//! response or a second tab: accepted. Any older jti means the token was copied, so the session
//! is revoked and both holders log in again.

use std::future::Future;

use time::{Duration, OffsetDateTime};
use uuid::Uuid;
use vinylkeeper_domain::user::Member;

use crate::auth::{MemberRepository, TokenRejection, check_member};
use crate::error::AppError;

/// Long enough for a retry after a lost response, short enough that a copied token is not forgiven
pub const GRACE_PERIOD: Duration = Duration::seconds(60);
/// Expired sessions are kept a day (nothing reads them), then removed at the next login
pub const PURGE_AFTER: Duration = Duration::days(1);

/// The claims of a valid refresh token
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RefreshClaims {
    pub subject: String,
    pub version: Option<i64>,
    pub session_id: Option<String>,
    pub jti: Option<String>,
}

/// "web" gets cookies, "native" (the mobile apps) gets its tokens in the body
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Client {
    Web,
    Native,
}

impl Client {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Web => "web",
            Self::Native => "native",
        }
    }
}

pub trait RefreshTokens: Send + Sync {
    fn verify_refresh(&self, token: &str) -> Result<RefreshClaims, TokenRejection>;

    fn refresh_token(
        &self,
        member: &Member,
        session_id: Uuid,
        jti: &str,
        now: OffsetDateTime,
    ) -> Result<String, AppError>;

    /// Lifetime of a refresh token, and of its session
    fn refresh_lifetime(&self) -> Duration;
}

/// A row of refresh_sessions
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StoredSession {
    pub user_id: i32,
    pub current_jti: String,
    pub previous_jti: Option<String>,
    pub rotated_at: OffsetDateTime,
    pub expires_at: OffsetDateTime,
    pub revoked_at: Option<OffsetDateTime>,
}

pub struct NewSession<'a> {
    pub id: Uuid,
    pub user_id: i32,
    pub jti: &'a str,
    pub client: Client,
    pub now: OffsetDateTime,
    pub expires_at: OffsetDateTime,
}

pub trait SessionRepository: Send + Sync {
    /// Removes the sessions that expired before `before`, then stores the new one
    fn create(
        &self,
        session: NewSession<'_>,
        purge_before: OffsetDateTime,
    ) -> impl Future<Output = Result<(), AppError>> + Send;

    fn get(&self, id: Uuid)
    -> impl Future<Output = Result<Option<StoredSession>, AppError>> + Send;

    /// Compare-and-swap on the current jti: two requests with the same token cannot both win.
    /// The old jti becomes previous_jti. False when someone renewed it first.
    fn rotate(
        &self,
        id: Uuid,
        expected_jti: &str,
        new_jti: &str,
        now: OffsetDateTime,
        expires_at: OffsetDateTime,
    ) -> impl Future<Output = Result<bool, AppError>> + Send;

    fn revoke(
        &self,
        id: Uuid,
        now: OffsetDateTime,
    ) -> impl Future<Output = Result<(), AppError>> + Send;

    /// Exists, is the user's, is neither revoked nor expired
    fn is_live(
        &self,
        id: Uuid,
        user_id: i32,
        now: OffsetDateTime,
    ) -> impl Future<Output = Result<bool, AppError>> + Send;
}

fn revoked() -> AppError {
    AppError::Unauthorized("Session revoked")
}

fn new_jti() -> Result<String, AppError> {
    crate::random_hex()
}

/// Python's UUID(str(sid)) accepts the same spellings as Uuid::parse_str: hyphens or not, braces,
/// urn:uuid:, any case. Anything else is no session at all.
fn session_id(claims: &RefreshClaims) -> Option<Uuid> {
    claims
        .session_id
        .as_deref()
        .and_then(|sid| Uuid::parse_str(sid).ok())
}

pub struct SessionService<S, T, R> {
    sessions: S,
    tokens: T,
    members: R,
}

impl<S: SessionRepository, T: RefreshTokens, R: MemberRepository> SessionService<S, T, R> {
    pub fn new(sessions: S, tokens: T, members: R) -> Self {
        Self {
            sessions,
            tokens,
            members,
        }
    }

    /// A new session for a login: its first refresh token
    pub async fn open(
        &self,
        member: &Member,
        client: Client,
        now: OffsetDateTime,
    ) -> Result<String, AppError> {
        let (id, jti) = (Uuid::new_v4(), new_jti()?);
        let session = NewSession {
            id,
            user_id: member.id,
            jti: &jti,
            client,
            now,
            expires_at: now + self.tokens.refresh_lifetime(),
        };
        self.sessions.create(session, now - PURGE_AFTER).await?;
        self.tokens.refresh_token(member, id, &jti, now)
    }

    /// Checks a refresh token alone (decode_refresh_token)
    pub fn verify(&self, token: &str) -> Result<RefreshClaims, AppError> {
        self.tokens
            .verify_refresh(token)
            .map_err(|rejection| match rejection {
                TokenRejection::Invalid => AppError::Unauthorized("Invalid refresh token"),
                TokenRejection::WrongType => AppError::Unauthorized("Invalid token type"),
            })
    }

    /// The member of a refresh token, with a session that is still live (get_refresh_user).
    /// A token without session is refused: they all expired in November 2026 (decision Q7).
    /// The member of the refresh token, whatever their state: who the request is from, for the
    /// logs, even when the refresh is then refused
    pub async fn find(&self, claims: &RefreshClaims) -> Result<Option<Member>, AppError> {
        self.members.find_by_uuid(&claims.subject).await
    }

    /// The member found, still there, active and not revoked, with a live session
    pub async fn member(
        &self,
        member: Option<Member>,
        claims: &RefreshClaims,
        now: OffsetDateTime,
    ) -> Result<Member, AppError> {
        let member = check_member(member, claims.version)?;
        let Some(id) = session_id(claims) else {
            return Err(revoked());
        };
        if !self.sessions.is_live(id, member.id, now).await? {
            return Err(revoked());
        }
        Ok(member)
    }

    /// The next refresh token of the session. A token older than the previous one, or the
    /// previous one after the grace period, revokes the session.
    pub async fn rotate(
        &self,
        member: &Member,
        claims: &RefreshClaims,
        now: OffsetDateTime,
    ) -> Result<String, AppError> {
        let (Some(id), Some(jti)) = (session_id(claims), claims.jti.as_deref()) else {
            return Err(revoked());
        };
        // A second pass only when another request renewed the token between our read and write
        for _ in 0..2 {
            let session = self.sessions.get(id).await?.ok_or_else(revoked)?;
            if session.user_id != member.id
                || session.revoked_at.is_some()
                || session.expires_at <= now
            {
                return Err(revoked());
            }
            let in_grace = session.previous_jti.as_deref() == Some(jti)
                && now - session.rotated_at <= GRACE_PERIOD;
            if jti != session.current_jti && !in_grace {
                self.sessions.revoke(id, now).await?;
                tracing::warn!(
                    "Refresh token reused: session {id} of user {} revoked",
                    member.username
                );
                return Err(revoked());
            }
            let new_jti = new_jti()?;
            let expires_at = now + self.tokens.refresh_lifetime();
            if self
                .sessions
                .rotate(id, &session.current_jti, &new_jti, now, expires_at)
                .await?
            {
                return self.tokens.refresh_token(member, id, &new_jti, now);
            }
        }
        Err(revoked())
    }

    /// Logout of this device. Never fails: logging out must always work.
    pub async fn revoke(&self, claims: &RefreshClaims, now: OffsetDateTime) {
        let Some(id) = session_id(claims) else {
            return;
        };
        if let Err(error) = self.sessions.revoke(id, now).await {
            tracing::warn!("Session not revoked at logout: {error}");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_jti_is_32_hex_digits() {
        let jti = new_jti().unwrap();
        assert_eq!(jti.len(), 32);
        assert!(
            jti.chars()
                .all(|c| c.is_ascii_hexdigit() && !c.is_uppercase())
        );
    }

    #[test]
    fn session_ids_are_read_like_python() {
        let claims = |sid: &str| RefreshClaims {
            subject: String::new(),
            version: None,
            session_id: Some(sid.to_owned()),
            jti: None,
        };
        let id = "a8098c1a-f86e-11da-bd1a-00112444be1e";
        for spelling in [
            id,
            "A8098C1AF86E11DABD1A00112444BE1E",
            "{a8098c1a-f86e-11da-bd1a-00112444be1e}",
            "urn:uuid:a8098c1a-f86e-11da-bd1a-00112444be1e",
        ] {
            assert_eq!(
                session_id(&claims(spelling))
                    .map(|u| u.to_string())
                    .as_deref(),
                Some(id),
                "{spelling}"
            );
        }
        assert_eq!(session_id(&claims("nope")), None);
    }
}
