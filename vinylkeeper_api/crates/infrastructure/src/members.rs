//! The users table, with the name of each member's role

use sqlx::{FromRow, PgPool};
use thiserror::Error;
use time::{Duration, OffsetDateTime};
use vinylkeeper_application::auth::{Credentials, MemberRepository};
use vinylkeeper_application::credentials::CredentialRepository;
use vinylkeeper_application::error::AppError;
use vinylkeeper_application::signup::{EmailChange, NewMember, SignupRepository};
use vinylkeeper_domain::user::{Currency, Language, Member};

#[derive(Clone)]
pub struct PgMemberRepository {
    pool: PgPool,
}

impl PgMemberRepository {
    pub fn new(pool: PgPool) -> Self {
        Self { pool }
    }

    pub(crate) fn pool(&self) -> &PgPool {
        &self.pool
    }
}

#[derive(FromRow)]
struct MemberRow {
    id: i32,
    user_uuid: String,
    username: String,
    email: String,
    role: String,
    is_superuser: bool,
    is_active: bool,
    is_accepted_terms: bool,
    is_email_confirmed: bool,
    number_of_connections: i32,
    token_version: i32,
    preferred_currency: String,
    language: Option<String>,
    created_at: OffsetDateTime,
    password: String,
}

/// The CHECK constraints of the table rule these out. Python would fail on them too, when it
/// validates the response.
#[derive(Debug, Error)]
enum InvalidRow {
    #[error("user {0} has an unknown currency {1:?}")]
    Currency(i32, String),
    #[error("user {0} has an unknown language {1:?}")]
    Language(i32, String),
}

impl TryFrom<MemberRow> for Member {
    type Error = AppError;

    fn try_from(row: MemberRow) -> Result<Self, AppError> {
        let preferred_currency = Currency::from_code(&row.preferred_currency).ok_or_else(|| {
            AppError::unexpected(InvalidRow::Currency(row.id, row.preferred_currency.clone()))
        })?;
        let language = match row.language {
            None => None,
            Some(code) => Some(
                Language::from_code(&code)
                    .ok_or_else(|| AppError::unexpected(InvalidRow::Language(row.id, code)))?,
            ),
        };
        Ok(Self {
            id: row.id,
            user_uuid: row.user_uuid,
            username: row.username,
            email: row.email,
            role: row.role,
            is_superuser: row.is_superuser,
            is_active: row.is_active,
            is_accepted_terms: row.is_accepted_terms,
            is_email_confirmed: row.is_email_confirmed,
            number_of_connections: row.number_of_connections,
            token_version: row.token_version,
            preferred_currency,
            language,
            created_at: row.created_at,
        })
    }
}

/// The columns of a member, then the password hash, from users u joined to roles r
macro_rules! member_select {
    ($where:literal) => {
        concat!(
            "SELECT u.id, u.user_uuid::text AS user_uuid, u.username, u.email, r.name AS role, \
                    u.is_superuser, u.is_active, u.is_accepted_terms, u.is_email_confirmed, \
                    u.number_of_connections, u.token_version, u.preferred_currency, u.language, \
                    u.created_at, u.password \
             FROM users u JOIN roles r ON r.id = u.role_id WHERE ",
            $where
        )
    };
}

impl MemberRepository for PgMemberRepository {
    async fn find_by_uuid(&self, user_uuid: &str) -> Result<Option<Member>, AppError> {
        // A subject that is not a UUID fails in PostgreSQL, as it fails in SQLAlchemy: a 500
        let row: Option<MemberRow> = sqlx::query_as(member_select!("u.user_uuid = $1::uuid"))
            .bind(user_uuid)
            .fetch_optional(&self.pool)
            .await
            .map_err(AppError::unexpected)?;
        row.map(Member::try_from).transpose()
    }

    async fn find_by_email(&self, email: &str) -> Result<Option<Credentials>, AppError> {
        // lower() on both sides uses the database's own case rules, as in get_user_by_email
        let row: Option<MemberRow> = sqlx::query_as(member_select!("lower(u.email) = lower($1)"))
            .bind(email)
            .fetch_optional(&self.pool)
            .await
            .map_err(AppError::unexpected)?;
        let Some(mut row) = row else {
            return Ok(None);
        };
        let password_hash = std::mem::take(&mut row.password);
        Ok(Some(Credentials {
            member: Member::try_from(row)?,
            password_hash,
        }))
    }

    async fn record_login(&self, id: i32, now: OffsetDateTime) -> Result<(), AppError> {
        let query = sqlx::query(
            "UPDATE users SET number_of_connections = number_of_connections + 1, \
                 last_login = $2, last_seen_at = $2 WHERE id = $1",
        )
        .bind(id)
        .bind(now);
        updated_one(query.execute(&self.pool).await, id)
    }

    async fn touch_last_seen(
        &self,
        id: i32,
        now: OffsetDateTime,
        interval: Duration,
    ) -> Result<bool, AppError> {
        let result = sqlx::query(
            "UPDATE users SET last_seen_at = $2 \
             WHERE id = $1 AND (last_seen_at IS NULL OR last_seen_at < $3)",
        )
        .bind(id)
        .bind(now)
        .bind(now - interval)
        .execute(&self.pool)
        .await
        .map_err(AppError::unexpected)?;
        Ok(result.rows_affected() > 0)
    }

    async fn set_preferred_currency(&self, id: i32, currency: Currency) -> Result<(), AppError> {
        let query = sqlx::query("UPDATE users SET preferred_currency = $1 WHERE id = $2")
            .bind(currency.code())
            .bind(id);
        updated_one(query.execute(&self.pool).await, id)
    }

    async fn set_language(&self, id: i32, language: Option<Language>) -> Result<(), AppError> {
        let query = sqlx::query("UPDATE users SET language = $1 WHERE id = $2")
            .bind(language.map(Language::code))
            .bind(id);
        updated_one(query.execute(&self.pool).await, id)
    }
}

impl SignupRepository for PgMemberRepository {
    async fn is_email_taken(&self, email: &str) -> Result<bool, AppError> {
        sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM users WHERE lower(email) = lower($1))")
            .bind(email)
            .fetch_one(&self.pool)
            .await
            .map_err(AppError::unexpected)
    }

    async fn is_username_taken(&self, username: &str) -> Result<bool, AppError> {
        sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM users WHERE username = $1)")
            .bind(username)
            .fetch_one(&self.pool)
            .await
            .map_err(AppError::unexpected)
    }

    async fn create(&self, member: NewMember<'_>, now: OffsetDateTime) -> Result<Member, AppError> {
        let mut tx = self.pool.begin().await.map_err(AppError::unexpected)?;
        // The role is looked up by name: role ids depend on the order the reference data was
        // inserted in each database. A unique violation (an account created meanwhile with the
        // same email or username) is a 500, as the IntegrityError of SQLAlchemy.
        let id: Option<i32> = sqlx::query_scalar(
            "INSERT INTO users (user_uuid, username, email, password, role_id, \
                 is_accepted_terms, is_active, is_superuser, is_email_confirmed, timezone, \
                 number_of_connections, last_login, last_seen_at, token_version) \
             SELECT $1, $2, $3, $4, r.id, true, true, false, false, $5, 1, $6, $6, 0 \
             FROM roles r WHERE r.name = 'user' \
             RETURNING id",
        )
        .bind(member.user_uuid)
        .bind(member.username)
        .bind(member.email)
        .bind(member.password_hash)
        .bind(member.timezone)
        .bind(now)
        .fetch_optional(&mut *tx)
        .await
        .map_err(AppError::unexpected)?;
        let id = id.ok_or(AppError::DefaultRoleMissing)?;

        sqlx::query(
            "INSERT INTO collections (name, description, is_public, share_token, owner_id) \
             VALUES ($1, 'My first collection', false, $2, $3)",
        )
        .bind(format!("{}'s collection", member.username))
        .bind(member.share_token)
        .bind(id)
        .execute(&mut *tx)
        .await
        .map_err(AppError::unexpected)?;

        let row: MemberRow = sqlx::query_as(member_select!("u.id = $1"))
            .bind(id)
            .fetch_one(&mut *tx)
            .await
            .map_err(AppError::unexpected)?;
        tx.commit().await.map_err(AppError::unexpected)?;
        Member::try_from(row)
    }

    async fn confirm_email(&self, id: i32, email: &str) -> Result<bool, AppError> {
        let result =
            sqlx::query("UPDATE users SET is_email_confirmed = true WHERE id = $1 AND email = $2")
                .bind(id)
                .bind(email)
                .execute(&self.pool)
                .await
                .map_err(AppError::unexpected)?;
        Ok(result.rows_affected() > 0)
    }

    async fn change_email(
        &self,
        id: i32,
        current: &str,
        new: &str,
    ) -> Result<EmailChange, AppError> {
        let result = sqlx::query(
            "UPDATE users SET email = $3, is_email_confirmed = true WHERE id = $1 AND email = $2",
        )
        .bind(id)
        .bind(current)
        .bind(new)
        .execute(&self.pool)
        .await;
        match result {
            Ok(done) if done.rows_affected() > 0 => Ok(EmailChange::Changed),
            Ok(_) => Ok(EmailChange::Stale),
            Err(sqlx::Error::Database(error)) if error.is_unique_violation() => {
                Ok(EmailChange::Taken)
            }
            Err(error) => Err(AppError::unexpected(error)),
        }
    }
}

impl CredentialRepository for PgMemberRepository {
    async fn password_hash(&self, id: i32) -> Result<Option<String>, AppError> {
        sqlx::query_scalar("SELECT password FROM users WHERE id = $1")
            .bind(id)
            .fetch_optional(&self.pool)
            .await
            .map_err(AppError::unexpected)
    }

    async fn update_password(
        &self,
        id: i32,
        password_hash: &str,
        token_version: i32,
    ) -> Result<bool, AppError> {
        let result =
            sqlx::query("UPDATE users SET password = $2, token_version = $3 WHERE id = $1")
                .bind(id)
                .bind(password_hash)
                .bind(token_version)
                .execute(&self.pool)
                .await
                .map_err(AppError::unexpected)?;
        Ok(result.rows_affected() > 0)
    }

    async fn delete(&self, id: i32) -> Result<bool, AppError> {
        let mut tx = self.pool.begin().await.map_err(AppError::unexpected)?;
        // moderation_requests has no ON DELETE CASCADE; the other tables do
        sqlx::query("DELETE FROM moderation_requests WHERE user_id = $1")
            .bind(id)
            .execute(&mut *tx)
            .await
            .map_err(AppError::unexpected)?;
        let result = sqlx::query("DELETE FROM users WHERE id = $1")
            .bind(id)
            .execute(&mut *tx)
            .await
            .map_err(AppError::unexpected)?;
        tx.commit().await.map_err(AppError::unexpected)?;
        Ok(result.rows_affected() > 0)
    }
}

#[derive(Debug, Error)]
#[error("user {0} was deleted during the request")]
struct MemberGone(i32);

/// SQLAlchemy raises StaleDataError when the row of a loaded user is gone, which ends in a 500
fn updated_one(
    result: Result<sqlx::postgres::PgQueryResult, sqlx::Error>,
    id: i32,
) -> Result<(), AppError> {
    match result.map_err(AppError::unexpected)?.rows_affected() {
        0 => Err(AppError::unexpected(MemberGone(id))),
        _ => Ok(()),
    }
}
