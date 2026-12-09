//! What a member changes about their account, and what happens when a password is forgotten
//! (send_password_reset_email, check_reset_token, reset_password, change_password,
//! request_email_change, delete_user and send_contact_message in app/services/user_service.py).
//!
//! A new password bumps token_version: every token issued before is refused from then on, and
//! a pending email change is cancelled.

use std::collections::HashMap;
use std::future::Future;
use std::sync::Mutex;

use time::{Duration, OffsetDateTime};
use vinylkeeper_domain::user::Member;

use crate::auth::{MemberRepository, TokenRejection};
use crate::error::AppError;
use crate::login::Passwords;
use crate::mail::{Mail, Mailer};
use crate::signup::{EmailTokens, SignupRepository};

/// The claims of a valid reset link
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResetClaims {
    pub subject: String,
    /// Absent means 0, as for the tokens issued before token_version
    pub version: Option<i64>,
}

pub trait ResetTokens: Send + Sync {
    /// Valid until the member's token_version changes, or RESET_TOKEN_EXPIRE_MINUTES
    fn reset_token(&self, member: &Member, now: OffsetDateTime) -> Result<String, AppError>;

    fn verify_reset(&self, token: &str) -> Result<ResetClaims, TokenRejection>;
}

pub trait CredentialRepository: Send + Sync {
    /// The stored hash, None when the account is gone
    fn password_hash(
        &self,
        id: i32,
    ) -> impl Future<Output = Result<Option<String>, AppError>> + Send;

    /// The new hash and token_version. False when no row changed.
    fn update_password(
        &self,
        id: i32,
        password_hash: &str,
        token_version: i32,
    ) -> impl Future<Output = Result<bool, AppError>> + Send;

    /// The account, its moderation requests, and through the foreign keys everything else it
    /// owns. False when it was already gone.
    fn delete(&self, id: i32) -> impl Future<Output = Result<bool, AppError>> + Send;
}

/// One reset link per email address and per minute
pub const RESET_REQUEST_INTERVAL: Duration = Duration::minutes(1);

/// When each email address last asked for a reset link, kept in memory: the API runs as one
/// process, and a restart only lets one more link through. The same rule applies whether the
/// account exists or not, so the answer never tells.
#[derive(Default)]
pub struct ResetRequests(Mutex<HashMap<String, OffsetDateTime>>);

impl ResetRequests {
    /// Records the request, or refuses it when the address asked less than a minute ago.
    /// Entries older than the interval are dropped on the way, so the map stays small.
    pub fn allow(&self, email: &str, now: OffsetDateTime) -> bool {
        let mut last = self
            .0
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        last.retain(|_, at| now - *at < RESET_REQUEST_INTERVAL);
        if last.contains_key(email) {
            return false;
        }
        last.insert(email.to_owned(), now);
        true
    }
}

pub struct CredentialsService<R, P, T, M> {
    members: R,
    passwords: P,
    tokens: T,
    mailer: M,
    /// EMAIL_ADMIN, who receives the contact form, in development too
    admin_email: String,
    reset_requests: ResetRequests,
}

impl<R, P, T, M> CredentialsService<R, P, T, M>
where
    R: MemberRepository + SignupRepository + CredentialRepository,
    P: Passwords,
    T: ResetTokens + EmailTokens,
    M: Mailer,
{
    pub fn new(members: R, passwords: P, tokens: T, mailer: M, admin_email: String) -> Self {
        Self {
            members,
            passwords,
            tokens,
            mailer,
            admin_email,
            reset_requests: ResetRequests::default(),
        }
    }

    /// The member a reset link goes to, if the email has an account. The link leaves after the
    /// response (send_reset): the time to answer must not tell whether the account exists.
    /// A second request for the same address within a minute is refused, account or not.
    pub async fn reset_recipient(
        &self,
        email: &str,
        now: OffsetDateTime,
    ) -> Result<Option<Member>, AppError> {
        let email = crate::login::normalize_email(email);
        if !self.reset_requests.allow(&email, now) {
            return Err(AppError::QuotaExceeded(
                "A reset link was sent less than a minute ago: wait before asking for another one",
            ));
        }
        Ok(self
            .members
            .find_by_email(&email)
            .await?
            .map(|credentials| credentials.member))
    }

    /// Never fails: the response is already gone
    pub async fn send_reset(&self, member: &Member, now: OffsetDateTime) {
        let token = match self.tokens.reset_token(member, now) {
            Ok(token) => token,
            Err(error) => {
                tracing::error!("Failed to create reset token\n{error}");
                return;
            }
        };
        if self
            .mailer
            .send(&member.email, Mail::PasswordReset { token: &token })
            .await
        {
            crate::activity!(member.username, "asked for a password reset link");
        } else {
            tracing::error!(
                "Failed to send password reset email for user {}",
                member.username
            );
        }
    }

    /// The member of a reset link that can still be used
    async fn reset_member(&self, token: &str) -> Result<(Option<Member>, i64), AppError> {
        let claims = self
            .tokens
            .verify_reset(token)
            .map_err(|_| AppError::InvalidResetToken)?;
        let member = self.members.find_by_uuid(&claims.subject).await?;
        Ok((member, claims.version.unwrap_or(0)))
    }

    /// Whether a reset link still works, changing nothing
    pub async fn check_reset_token(&self, token: &str) -> Result<(), AppError> {
        match self.reset_member(token).await? {
            (Some(member), version) if version == i64::from(member.token_version) => Ok(()),
            _ => Err(AppError::InvalidResetToken),
        }
    }

    /// The new password, then every session and this link revoked
    pub async fn reset_password(&self, token: &str, new_password: &str) -> Result<(), AppError> {
        let (member, version) = self.reset_member(token).await?;
        let member = member.ok_or(AppError::UserNotFound)?;
        // The link was used already, or the password changed since it was sent
        if version != i64::from(member.token_version) {
            return Err(AppError::InvalidResetToken);
        }
        self.update_password(&member, new_password).await?;
        crate::activity!(
            member.username,
            "reset their password with the emailed link"
        );
        Ok(())
    }

    /// The member with their new token_version, for the tokens of this session. The other
    /// sessions are revoked.
    pub async fn change_password(
        &self,
        member: &Member,
        current_password: &str,
        new_password: &str,
    ) -> Result<Member, AppError> {
        if !self.verify_current(member, current_password).await? {
            return Err(AppError::InvalidCredentials);
        }
        let member = self.update_password(member, new_password).await?;
        crate::activity!(member.username, "changed their password");
        Ok(member)
    }

    /// The email changes only when the link sent to the new address is opened. The current
    /// address gets a notice, so a change asked from a stolen session does not go unnoticed.
    pub async fn request_email_change(
        &self,
        member: &Member,
        new_email: &str,
        current_password: &str,
        now: OffsetDateTime,
    ) -> Result<(), AppError> {
        if !self.verify_current(member, current_password).await? {
            return Err(AppError::WrongCurrentPassword);
        }
        if new_email == member.email.to_lowercase() {
            return Err(AppError::SameEmail);
        }
        if self.members.is_email_taken(new_email).await? {
            return Err(AppError::DuplicateEmail(new_email.to_owned()));
        }
        let token = self.tokens.change_token(member, new_email, now)?;
        let confirmation = Mail::EmailChangeConfirmation {
            username: &member.username,
            new_email,
            token: &token,
        };
        if !self.mailer.send(new_email, confirmation).await {
            tracing::error!(
                "Failed to send email change confirmation of user {}",
                member.username
            );
            return Err(AppError::MailNotSent);
        }
        crate::activity!(member.username, "asked to change their email address");
        let notice = Mail::EmailChangeNotice {
            username: &member.username,
            new_email,
        };
        if !self.mailer.send(&member.email, notice).await {
            tracing::error!(
                "Failed to send email change notice of user {}",
                member.username
            );
        }
        Ok(())
    }

    pub async fn delete(&self, member: &Member) -> Result<(), AppError> {
        if !self.members.delete(member.id).await? {
            return Err(AppError::UserNotFound);
        }
        crate::activity!(member.username, "deleted their account");
        Ok(())
    }

    /// Sent within the request: the member is told whether the message really left. Returns
    /// the time it was sent.
    pub async fn contact(
        &self,
        member: &Member,
        subject: &str,
        message: &str,
        now: OffsetDateTime,
    ) -> Result<OffsetDateTime, AppError> {
        let mail = Mail::ContactMessage {
            username: &member.username,
            email: &member.email,
            user_id: member.id,
            subject,
            message,
            sent_at: now,
        };
        if !self.mailer.send(&self.admin_email, mail).await {
            tracing::error!("Failed to send contact message of user {}", member.username);
            return Err(AppError::ContactNotSent);
        }
        crate::activity!(member.username, "sent a contact message");
        Ok(now)
    }

    /// A hash that cannot be read is a 500, as InvalidHashError in Python
    async fn verify_current(&self, member: &Member, password: &str) -> Result<bool, AppError> {
        let hash = self
            .members
            .password_hash(member.id)
            .await?
            .ok_or(AppError::PasswordUpdateFailed)?;
        self.passwords.verify(&hash, password).await
    }

    async fn update_password(
        &self,
        member: &Member,
        new_password: &str,
    ) -> Result<Member, AppError> {
        let hash = self.passwords.hash(new_password).await?;
        let token_version = member.token_version + 1;
        if !self
            .members
            .update_password(member.id, &hash, token_version)
            .await?
        {
            return Err(AppError::PasswordUpdateFailed);
        }
        Ok(Member {
            token_version,
            ..member.clone()
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(seconds: i64) -> OffsetDateTime {
        OffsetDateTime::from_unix_timestamp(1_793_491_200 + seconds).unwrap()
    }

    #[test]
    fn one_reset_request_per_address_and_per_minute() {
        let requests = ResetRequests::default();
        assert!(requests.allow("zoe@example.org", at(0)));
        assert!(!requests.allow("zoe@example.org", at(59)));
        // Another address is not held back
        assert!(requests.allow("tom@example.org", at(30)));
        assert!(requests.allow("zoe@example.org", at(60)));
        assert!(!requests.allow("tom@example.org", at(60)));
    }

    #[test]
    fn old_requests_leave_the_map() {
        let requests = ResetRequests::default();
        for index in 0..100 {
            assert!(requests.allow(&format!("member{index}@example.org"), at(0)));
        }
        assert!(requests.allow("zoe@example.org", at(61)));
        assert_eq!(requests.0.lock().unwrap().len(), 1);
    }
}
