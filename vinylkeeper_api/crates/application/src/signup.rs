//! Sign up and confirmation of the email address (create_user, send_welcome_email,
//! resend_email_confirmation and confirm_email in app/services/user_service.py).
//!
//! An account is usable at once: the confirmation link only sets is_email_confirmed, it never
//! blocks the login.

use std::future::Future;

use time::OffsetDateTime;
use uuid::Uuid;
use vinylkeeper_domain::email::ValidEmail;
use vinylkeeper_domain::user::Member;

use crate::auth::{MemberRepository, TokenRejection};
use crate::error::AppError;
use crate::login::Passwords;
pub use crate::mail::{Mail, Mailer};

/// A sign up form that passed the validation of the request
#[derive(Debug, Clone)]
pub struct NewAccount {
    pub username: String,
    /// As normalized by the email validation, lower case
    pub email: String,
    pub password: String,
    pub timezone: String,
}

pub struct NewMember<'a> {
    pub user_uuid: Uuid,
    pub username: &'a str,
    pub email: &'a str,
    pub password_hash: &'a str,
    pub timezone: &'a str,
    /// The key of the public link of the first collection
    pub share_token: &'a str,
}

/// What happened to an email change applied from its link
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EmailChange {
    Changed,
    /// The account no longer has the email the link was sent for
    Stale,
    /// Another account took the address meanwhile (unique index)
    Taken,
}

pub trait SignupRepository: Send + Sync {
    /// Compared in lower case on both sides
    fn is_email_taken(&self, email: &str) -> impl Future<Output = Result<bool, AppError>> + Send;

    fn is_username_taken(
        &self,
        username: &str,
    ) -> impl Future<Output = Result<bool, AppError>> + Send;

    /// In one transaction: the account with the role "user", its first collection, and its first
    /// connection at `now`. DefaultRoleMissing when the role does not exist.
    fn create(
        &self,
        member: NewMember<'_>,
        now: OffsetDateTime,
    ) -> impl Future<Output = Result<Member, AppError>> + Send;

    /// Only while `email` is still the email of the account. True when a row changed.
    fn confirm_email(
        &self,
        id: i32,
        email: &str,
    ) -> impl Future<Output = Result<bool, AppError>> + Send;

    /// The new email, confirmed, only while the account still has `current`
    fn change_email(
        &self,
        id: i32,
        current: &str,
        new: &str,
    ) -> impl Future<Output = Result<EmailChange, AppError>> + Send;
}

/// Registration email or email change
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EmailTokenKind {
    Confirm,
    Change,
}

/// The claims of a valid confirmation link
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EmailClaims {
    pub subject: String,
    pub kind: EmailTokenKind,
    /// The address to confirm, or the new address of a change
    pub email: String,
    /// The address of the account when a change was asked
    pub current_email: Option<String>,
    pub version: Option<i64>,
}

pub trait EmailTokens: Send + Sync {
    /// The link of the registration email: confirms this very address, not a later one
    fn confirmation_token(&self, member: &Member, now: OffsetDateTime) -> Result<String, AppError>;

    /// The link sent to a new address. Valid while the account keeps its current email and its
    /// token_version: a password reset cancels a pending change.
    fn change_token(
        &self,
        member: &Member,
        new_email: &str,
        now: OffsetDateTime,
    ) -> Result<String, AppError>;

    fn verify_email_token(&self, token: &str) -> Result<EmailClaims, TokenRejection>;
}

/// The DNS check of email_validator: the domain must exist and accept mail
pub trait MailDomains: Send + Sync {
    /// Err with the reason, for the logs, when the domain cannot receive mail
    fn check(&self, email: &ValidEmail) -> impl Future<Output = Result<(), String>> + Send;
}

pub struct SignupService<R, P, T, M> {
    members: R,
    passwords: P,
    tokens: T,
    mailer: M,
    /// Who is told about new members. None in development.
    admin_email: Option<String>,
}

impl<R, P, T, M> SignupService<R, P, T, M>
where
    R: MemberRepository + SignupRepository,
    P: Passwords,
    T: EmailTokens,
    M: Mailer,
{
    pub fn new(
        members: R,
        passwords: P,
        tokens: T,
        mailer: M,
        admin_email: Option<String>,
    ) -> Self {
        Self {
            members,
            passwords,
            tokens,
            mailer,
            admin_email,
        }
    }

    /// The new account, with its first collection and its first connection
    pub async fn register(
        &self,
        account: &NewAccount,
        now: OffsetDateTime,
    ) -> Result<Member, AppError> {
        if self.members.is_email_taken(&account.email).await? {
            return Err(AppError::DuplicateEmail(account.email.clone()));
        }
        if self.members.is_username_taken(&account.username).await? {
            return Err(AppError::DuplicateUsername(account.username.clone()));
        }
        let password_hash = self.passwords.hash(&account.password).await?;
        let share_token = crate::random_hex()?;
        let new = NewMember {
            user_uuid: Uuid::new_v4(),
            username: &account.username,
            email: &account.email,
            password_hash: &password_hash,
            timezone: &account.timezone,
            share_token: &share_token,
        };
        let member = self.members.create(new, now).await?;
        crate::activity!(member.username, "signed up");
        Ok(member)
    }

    /// Welcome and link to confirm the address. Sent after the response, never fails.
    pub async fn send_welcome(&self, member: &Member, now: OffsetDateTime) {
        let token = match self.tokens.confirmation_token(member, now) {
            Ok(token) => token,
            Err(error) => {
                tracing::error!(
                    "Failed to send welcome email of user {}: {error}",
                    member.username
                );
                return;
            }
        };
        let mail = Mail::Welcome {
            username: &member.username,
            token: &token,
        };
        if !self.mailer.send(&member.email, mail).await {
            tracing::error!("Failed to send welcome email of user {}", member.username);
        }
    }

    /// Tells the admin about a new member, except in development or for an admin account
    pub async fn notify_admin(&self, member: &Member) {
        let Some(admin_email) = &self.admin_email else {
            return;
        };
        if member.is_admin() {
            return;
        }
        let mail = Mail::NewUserRegistered {
            username: &member.username,
            user_email: &member.email,
        };
        if !self.mailer.send(admin_email, mail).await {
            tracing::error!(
                "Failed to send new user email to admin for user {}",
                member.username
            );
        }
    }

    /// A new confirmation link. False when the email is already confirmed.
    pub async fn resend_confirmation(
        &self,
        member: &Member,
        now: OffsetDateTime,
    ) -> Result<bool, AppError> {
        if member.is_email_confirmed {
            return Ok(false);
        }
        let token = self.tokens.confirmation_token(member, now)?;
        let mail = Mail::EmailConfirmation {
            username: &member.username,
            token: &token,
        };
        if !self.mailer.send(&member.email, mail).await {
            tracing::error!(
                "Failed to send confirmation email of user {}",
                member.username
            );
            return Err(AppError::MailNotSent);
        }
        Ok(true)
    }

    /// Applies a confirmation link: confirms the registration email, or replaces the email.
    /// Opening the same link twice succeeds. Returns the confirmed address.
    pub async fn confirm_email(&self, token: &str) -> Result<String, AppError> {
        let claims = self
            .tokens
            .verify_email_token(token)
            .map_err(|_| AppError::InvalidEmailToken)?;
        let member = self
            .members
            .find_by_uuid(&claims.subject)
            .await?
            .ok_or(AppError::InvalidEmailToken)?;
        let email = claims.email;

        if claims.kind == EmailTokenKind::Confirm {
            // The email changed since this link was sent
            if member.email != email {
                return Err(AppError::InvalidEmailToken);
            }
            if !member.is_email_confirmed {
                self.members.confirm_email(member.id, &email).await?;
                crate::activity!(member.username, "confirmed their email address");
            }
            return Ok(email);
        }

        // Already applied: the link was opened twice
        if member.email == email {
            return Ok(email);
        }
        let Some(current) = claims
            .current_email
            .filter(|current| *current == member.email)
        else {
            return Err(AppError::InvalidEmailToken);
        };
        if claims.version.unwrap_or(0) != i64::from(member.token_version) {
            return Err(AppError::InvalidEmailToken);
        }
        if self.members.is_email_taken(&email).await? {
            return Err(AppError::DuplicateEmail(email));
        }
        match self
            .members
            .change_email(member.id, &current, &email)
            .await?
        {
            EmailChange::Changed => {
                crate::activity!(member.username, "changed their email address");
                Ok(email)
            }
            EmailChange::Stale => Err(AppError::InvalidEmailToken),
            EmailChange::Taken => Err(AppError::DuplicateEmail(email)),
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;

    use time::Duration;
    use vinylkeeper_domain::user::{Currency, Language};

    use super::*;
    use crate::auth::Credentials;

    /// Only the mails are looked at: the repository is never reached
    struct NoDatabase;

    impl MemberRepository for NoDatabase {
        async fn find_by_uuid(&self, _: &str) -> Result<Option<Member>, AppError> {
            unreachable!()
        }
        async fn find_by_email(&self, _: &str) -> Result<Option<Credentials>, AppError> {
            unreachable!()
        }
        async fn record_login(&self, _: i32, _: OffsetDateTime) -> Result<(), AppError> {
            unreachable!()
        }
        async fn touch_last_seen(
            &self,
            _: i32,
            _: OffsetDateTime,
            _: Duration,
        ) -> Result<bool, AppError> {
            unreachable!()
        }
        async fn set_preferred_currency(&self, _: i32, _: Currency) -> Result<(), AppError> {
            unreachable!()
        }
        async fn set_language(&self, _: i32, _: Option<Language>) -> Result<(), AppError> {
            unreachable!()
        }
    }

    impl SignupRepository for NoDatabase {
        async fn is_email_taken(&self, _: &str) -> Result<bool, AppError> {
            unreachable!()
        }
        async fn is_username_taken(&self, _: &str) -> Result<bool, AppError> {
            unreachable!()
        }
        async fn create(&self, _: NewMember<'_>, _: OffsetDateTime) -> Result<Member, AppError> {
            unreachable!()
        }
        async fn confirm_email(&self, _: i32, _: &str) -> Result<bool, AppError> {
            unreachable!()
        }
        async fn change_email(&self, _: i32, _: &str, _: &str) -> Result<EmailChange, AppError> {
            unreachable!()
        }
    }

    struct NoPasswords;

    impl Passwords for NoPasswords {
        async fn verify(&self, _: &str, _: &str) -> Result<bool, AppError> {
            unreachable!()
        }
        async fn verify_unknown_account(&self, _: &str) {}
        async fn hash(&self, _: &str) -> Result<String, AppError> {
            unreachable!()
        }
    }

    struct Tokens;

    impl EmailTokens for Tokens {
        fn confirmation_token(
            &self,
            member: &Member,
            _: OffsetDateTime,
        ) -> Result<String, AppError> {
            Ok(format!("token-of-{}", member.username))
        }
        fn change_token(&self, _: &Member, _: &str, _: OffsetDateTime) -> Result<String, AppError> {
            unreachable!()
        }
        fn verify_email_token(&self, _: &str) -> Result<EmailClaims, TokenRejection> {
            Err(TokenRejection::Invalid)
        }
    }

    /// Records each mail as "recipient: what", and fails when told to
    #[derive(Default)]
    struct Outbox {
        sent: Mutex<Vec<String>>,
        failing: bool,
    }

    impl Mailer for Outbox {
        async fn send(&self, to: &str, mail: Mail<'_>) -> bool {
            let what = match mail {
                Mail::Welcome { username, token } => format!("welcome {username} {token}"),
                Mail::EmailConfirmation { username, token } => {
                    format!("confirm {username} {token}")
                }
                Mail::NewUserRegistered {
                    username,
                    user_email,
                } => format!("new user {username} {user_email}"),
                other => format!("{other:?}"),
            };
            if let Ok(mut sent) = self.sent.lock() {
                sent.push(format!("{to}: {what}"));
            }
            !self.failing
        }
    }

    fn service(
        admin: Option<&str>,
        failing: bool,
    ) -> SignupService<NoDatabase, NoPasswords, Tokens, Outbox> {
        let outbox = Outbox {
            failing,
            ..Outbox::default()
        };
        SignupService::new(
            NoDatabase,
            NoPasswords,
            Tokens,
            outbox,
            admin.map(str::to_owned),
        )
    }

    fn member(role: &str, is_superuser: bool, is_email_confirmed: bool) -> Member {
        Member {
            id: 8,
            user_uuid: "88888888-8888-4888-8888-888888888888".to_owned(),
            username: "newbie".to_owned(),
            email: "newbie@example.org".to_owned(),
            role: role.to_owned(),
            is_superuser,
            is_active: true,
            is_accepted_terms: true,
            is_email_confirmed,
            number_of_connections: 1,
            token_version: 0,
            preferred_currency: Currency::Eur,
            language: None,
            created_at: OffsetDateTime::UNIX_EPOCH,
        }
    }

    fn sent(service: &SignupService<NoDatabase, NoPasswords, Tokens, Outbox>) -> Vec<String> {
        service
            .mailer
            .sent
            .lock()
            .map(|sent| sent.clone())
            .unwrap_or_default()
    }

    #[tokio::test]
    async fn a_new_member_is_welcomed_and_the_admin_told() {
        let service = service(Some("admin@example.org"), false);
        let newbie = member("user", false, false);
        service
            .send_welcome(&newbie, OffsetDateTime::now_utc())
            .await;
        service.notify_admin(&newbie).await;
        assert_eq!(
            sent(&service),
            [
                "newbie@example.org: welcome newbie token-of-newbie",
                "admin@example.org: new user newbie newbie@example.org",
            ]
        );
    }

    #[tokio::test]
    async fn the_admin_is_not_told_in_development_nor_about_an_admin() {
        let development = service(None, false);
        development
            .notify_admin(&member("user", false, false))
            .await;
        assert!(sent(&development).is_empty());

        let production = service(Some("admin@example.org"), false);
        production.notify_admin(&member("admin", true, false)).await;
        assert!(sent(&production).is_empty());
        // The role alone does not make an admin
        production
            .notify_admin(&member("admin", false, false))
            .await;
        assert_eq!(sent(&production).len(), 1);
    }

    #[tokio::test]
    async fn a_resent_link_fails_loudly_when_the_mail_does_not_leave() {
        let confirmed = service(None, false);
        assert!(
            !confirmed
                .resend_confirmation(&member("user", false, true), OffsetDateTime::now_utc())
                .await
                .unwrap()
        );
        assert!(sent(&confirmed).is_empty());

        let working = service(None, false);
        assert!(
            working
                .resend_confirmation(&member("user", false, false), OffsetDateTime::now_utc())
                .await
                .unwrap()
        );
        assert_eq!(
            sent(&working),
            ["newbie@example.org: confirm newbie token-of-newbie"]
        );

        let failing = service(None, true);
        let result = failing
            .resend_confirmation(&member("user", false, false), OffsetDateTime::now_utc())
            .await;
        assert!(matches!(result, Err(AppError::MailNotSent)));
    }

    #[tokio::test]
    async fn a_link_that_cannot_be_read_is_refused_before_any_lookup() {
        let result = service(None, false).confirm_email("nope").await;
        assert!(matches!(result, Err(AppError::InvalidEmailToken)));
    }
}
