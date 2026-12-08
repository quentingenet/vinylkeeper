//! The login form (login in app/endpoints/users.py, authenticate in app/services/user_service.py)

use std::future::Future;

use time::{Duration, OffsetDateTime};
use vinylkeeper_domain::user::Member;

use crate::auth::MemberRepository;
use crate::error::AppError;

/// Password hashes. Implementations keep the slow work off the async workers.
pub trait Passwords: Send + Sync {
    /// False on a wrong password. An error when the stored hash cannot be read.
    fn verify(
        &self,
        hash: &str,
        password: &str,
    ) -> impl Future<Output = Result<bool, AppError>> + Send;

    /// The same work as a real check, for an email that has no account. Never fails.
    fn verify_unknown_account(&self, password: &str) -> impl Future<Output = ()> + Send;

    fn hash(&self, password: &str) -> impl Future<Output = Result<String, AppError>> + Send;
}

/// The frontend refreshes every 25 minutes: last_seen_at is written once an hour at most
pub const LAST_SEEN_INTERVAL: Duration = Duration::hours(1);

pub struct LoginService<R, P> {
    members: R,
    passwords: P,
}

impl<R: MemberRepository, P: Passwords> LoginService<R, P> {
    pub fn new(members: R, passwords: P) -> Self {
        Self { members, passwords }
    }

    /// The email as typed: trimmed and lowered here, as the login schema does. The connection is
    /// counted as soon as the password is right, before the account is checked.
    pub async fn login(
        &self,
        email: &str,
        password: &str,
        now: OffsetDateTime,
    ) -> Result<Member, AppError> {
        let email = normalize_email(email);
        let Some(credentials) = self.members.find_by_email(&email).await? else {
            // As long as a wrong password, so the answer does not tell the account exists
            self.passwords.verify_unknown_account(password).await;
            return Err(AppError::InvalidCredentials);
        };
        if !self
            .passwords
            .verify(&credentials.password_hash, password)
            .await?
        {
            return Err(AppError::InvalidCredentials);
        }
        let member = credentials.member;
        self.members.record_login(member.id, now).await?;
        if !member.is_active {
            return Err(AppError::AccountDisabled);
        }
        if !member.is_accepted_terms {
            return Err(AppError::TermsNotAccepted);
        }
        crate::activity!(member.username, "logged in");
        Ok(member)
    }

    /// The member is back without the login form (session restored by the refresh token). A
    /// statistic must not fail the refresh, so errors are only logged.
    pub async fn mark_seen(&self, member: &Member, now: OffsetDateTime) {
        match self
            .members
            .touch_last_seen(member.id, now, LAST_SEEN_INTERVAL)
            .await
        {
            Ok(true) => crate::activity!(member.username, "came back (session restored)"),
            Ok(false) => {}
            Err(error) => tracing::warn!(
                "last_seen_at not updated for user {}: {error}",
                member.username
            ),
        }
    }
}

/// _normalize_email_lookup: str.strip() then str.lower(), with no format check
pub(crate) fn normalize_email(email: &str) -> String {
    vinylkeeper_domain::text::python_strip(email).to_lowercase()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn emails_are_trimmed_and_lowered_like_python() {
        assert_eq!(
            normalize_email("  Alice@Example.ORG\n"),
            "alice@example.org"
        );
        assert_eq!(
            normalize_email("\u{1f}ÉLODIE@exemple.fr "),
            "élodie@exemple.fr"
        );
        // Same as Python: İ becomes i and a combining dot, a final sigma becomes ς
        assert_eq!(normalize_email("İ"), "i\u{307}");
        assert_eq!(normalize_email("ΟΔΟΣ"), "οδος");
    }
}
