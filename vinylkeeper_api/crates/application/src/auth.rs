//! Who sends a request, from its access token (get_current_user in app/utils/auth_utils/auth.py)

use std::future::Future;

use time::{Duration, OffsetDateTime};
use vinylkeeper_domain::user::{Currency, Language, Member};

use crate::error::AppError;

/// The claims of a valid access token that the session check uses
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AccessClaims {
    /// The user_uuid of the member
    pub subject: String,
    /// Tokens issued before token_version existed carry none, which means 0
    pub version: Option<i64>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TokenRejection {
    /// Not signed by the app, malformed or expired
    Invalid,
    /// A valid token of another type, a refresh token for instance
    WrongType,
}

pub trait AccessTokenVerifier: Send + Sync {
    fn verify_access(&self, token: &str) -> Result<AccessClaims, TokenRejection>;
}

/// Signs the access tokens. Refresh tokens are signed by the session service.
pub trait AccessTokenIssuer: Send + Sync {
    fn access_token(&self, member: &Member, now: OffsetDateTime) -> Result<String, AppError>;
}

/// A member with the hash of their password, for the login form only
pub struct Credentials {
    pub member: Member,
    pub password_hash: String,
}

pub trait MemberRepository: Send + Sync {
    fn find_by_uuid(
        &self,
        user_uuid: &str,
    ) -> impl Future<Output = Result<Option<Member>, AppError>> + Send;

    /// The email is compared in lower case on both sides: accounts created before emails were
    /// lowercased may hold capitals
    fn find_by_email(
        &self,
        email: &str,
    ) -> impl Future<Output = Result<Option<Credentials>, AppError>> + Send;

    /// One more connection, last_login and last_seen_at set to now
    fn record_login(
        &self,
        id: i32,
        now: OffsetDateTime,
    ) -> impl Future<Output = Result<(), AppError>> + Send;

    /// last_seen_at set to now unless it was set less than `interval` ago. True when written.
    fn touch_last_seen(
        &self,
        id: i32,
        now: OffsetDateTime,
        interval: Duration,
    ) -> impl Future<Output = Result<bool, AppError>> + Send;

    fn set_preferred_currency(
        &self,
        id: i32,
        currency: Currency,
    ) -> impl Future<Output = Result<(), AppError>> + Send;

    fn set_language(
        &self,
        id: i32,
        language: Option<Language>,
    ) -> impl Future<Output = Result<(), AppError>> + Send;
}

/// check_user_session: the member of a token must still exist, be active, and carry the
/// token_version of the token (absent means 0)
pub fn check_member(member: Option<Member>, version: Option<i64>) -> Result<Member, AppError> {
    let member = member.ok_or(AppError::Unauthorized("User not found"))?;
    if !member.is_active {
        return Err(AppError::Unauthorized("Account is disabled"));
    }
    if version.unwrap_or(0) != i64::from(member.token_version) {
        return Err(AppError::Unauthorized("Session revoked"));
    }
    Ok(member)
}

pub struct AuthService<V, R> {
    verifier: V,
    members: R,
}

impl<V: AccessTokenVerifier, R: MemberRepository> AuthService<V, R> {
    pub fn new(verifier: V, members: R) -> Self {
        Self { verifier, members }
    }

    /// Checks the token alone, before anything else is looked at (decode_token)
    pub fn verify(&self, token: &str) -> Result<AccessClaims, AppError> {
        self.verifier
            .verify_access(token)
            .map_err(|rejection| match rejection {
                TokenRejection::Invalid => AppError::Unauthorized("Invalid token"),
                TokenRejection::WrongType => AppError::Unauthorized("Invalid token type"),
            })
    }

    /// The member of verified claims, whatever their state: who the request is from, for the
    /// logs, even when the session is then refused
    pub async fn find(&self, claims: &AccessClaims) -> Result<Option<Member>, AppError> {
        self.members.find_by_uuid(&claims.subject).await
    }

    /// The member found, still there, active and not revoked
    pub fn check(&self, member: Option<Member>, claims: &AccessClaims) -> Result<Member, AppError> {
        check_member(member, claims.version)
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use super::*;

    struct Verifier;

    impl AccessTokenVerifier for Verifier {
        fn verify_access(&self, token: &str) -> Result<AccessClaims, TokenRejection> {
            match token {
                "refresh" => Err(TokenRejection::WrongType),
                "garbage" => Err(TokenRejection::Invalid),
                subject => Ok(AccessClaims {
                    subject: subject.to_owned(),
                    version: None,
                }),
            }
        }
    }

    struct Members(HashMap<&'static str, Member>);

    impl MemberRepository for Members {
        async fn find_by_uuid(&self, user_uuid: &str) -> Result<Option<Member>, AppError> {
            Ok(self.0.get(user_uuid).cloned())
        }

        async fn find_by_email(&self, _: &str) -> Result<Option<Credentials>, AppError> {
            Ok(None)
        }

        async fn record_login(&self, _: i32, _: OffsetDateTime) -> Result<(), AppError> {
            Ok(())
        }

        async fn touch_last_seen(
            &self,
            _: i32,
            _: OffsetDateTime,
            _: Duration,
        ) -> Result<bool, AppError> {
            Ok(false)
        }

        async fn set_preferred_currency(&self, _: i32, _: Currency) -> Result<(), AppError> {
            Ok(())
        }

        async fn set_language(&self, _: i32, _: Option<Language>) -> Result<(), AppError> {
            Ok(())
        }
    }

    fn member(is_active: bool, token_version: i32) -> Member {
        Member {
            id: 1,
            user_uuid: "11111111-1111-4111-8111-111111111111".to_owned(),
            username: "alice".to_owned(),
            email: "alice@example.org".to_owned(),
            role: "user".to_owned(),
            is_superuser: false,
            is_active,
            is_accepted_terms: true,
            is_email_confirmed: true,
            number_of_connections: 0,
            token_version,
            preferred_currency: Currency::Eur,
            language: None,
            created_at: OffsetDateTime::UNIX_EPOCH,
        }
    }

    fn service() -> AuthService<Verifier, Members> {
        let members = HashMap::from([
            ("alice", member(true, 0)),
            ("carol", member(false, 0)),
            ("dave", member(true, 2)),
        ]);
        AuthService::new(Verifier, Members(members))
    }

    async fn message(token: &str) -> String {
        let service = service();
        let result = match service.verify(token) {
            Ok(claims) => match service.find(&claims).await {
                Ok(member) => service.check(member, &claims).map(|_| ()),
                Err(error) => Err(error),
            },
            Err(error) => Err(error),
        };
        result
            .err()
            .map(|error| error.to_string())
            .unwrap_or_default()
    }

    #[tokio::test]
    async fn messages_are_those_of_the_python_backend() {
        assert_eq!(message("alice").await, "");
        assert_eq!(message("garbage").await, "Invalid token");
        assert_eq!(message("refresh").await, "Invalid token type");
        assert_eq!(message("nobody").await, "User not found");
        assert_eq!(message("carol").await, "Account is disabled");
        assert_eq!(message("dave").await, "Session revoked");
    }
}
