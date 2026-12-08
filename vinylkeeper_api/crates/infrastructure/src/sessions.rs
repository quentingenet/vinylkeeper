//! The refresh_sessions table (app/repositories/refresh_session_repository.py)

use sqlx::{FromRow, PgPool};
use time::OffsetDateTime;
use uuid::Uuid;
use vinylkeeper_application::error::AppError;
use vinylkeeper_application::session::{NewSession, SessionRepository, StoredSession};

#[derive(Clone)]
pub struct PgSessionRepository {
    pool: PgPool,
}

impl PgSessionRepository {
    pub fn new(pool: PgPool) -> Self {
        Self { pool }
    }
}

#[derive(FromRow)]
struct SessionRow {
    user_id: i32,
    current_jti: String,
    previous_jti: Option<String>,
    rotated_at: OffsetDateTime,
    expires_at: OffsetDateTime,
    revoked_at: Option<OffsetDateTime>,
}

impl SessionRepository for PgSessionRepository {
    async fn create(
        &self,
        session: NewSession<'_>,
        purge_before: OffsetDateTime,
    ) -> Result<(), AppError> {
        // One transaction, as in SessionService.open
        let mut transaction = self.pool.begin().await.map_err(AppError::unexpected)?;
        sqlx::query("DELETE FROM refresh_sessions WHERE expires_at < $1")
            .bind(purge_before)
            .execute(&mut *transaction)
            .await
            .map_err(AppError::unexpected)?;
        sqlx::query(
            "INSERT INTO refresh_sessions \
                (id, user_id, current_jti, client, created_at, rotated_at, expires_at) \
             VALUES ($1, $2, $3, $4, $5, $5, $6)",
        )
        .bind(session.id)
        .bind(session.user_id)
        .bind(session.jti)
        .bind(session.client.as_str())
        .bind(session.now)
        .bind(session.expires_at)
        .execute(&mut *transaction)
        .await
        .map_err(AppError::unexpected)?;
        transaction.commit().await.map_err(AppError::unexpected)
    }

    async fn get(&self, id: Uuid) -> Result<Option<StoredSession>, AppError> {
        let row: Option<SessionRow> = sqlx::query_as(
            "SELECT user_id, current_jti, previous_jti, rotated_at, expires_at, revoked_at \
             FROM refresh_sessions WHERE id = $1",
        )
        .bind(id)
        .fetch_optional(&self.pool)
        .await
        .map_err(AppError::unexpected)?;
        Ok(row.map(|row| StoredSession {
            user_id: row.user_id,
            current_jti: row.current_jti,
            previous_jti: row.previous_jti,
            rotated_at: row.rotated_at,
            expires_at: row.expires_at,
            revoked_at: row.revoked_at,
        }))
    }

    async fn rotate(
        &self,
        id: Uuid,
        expected_jti: &str,
        new_jti: &str,
        now: OffsetDateTime,
        expires_at: OffsetDateTime,
    ) -> Result<bool, AppError> {
        let result = sqlx::query(
            "UPDATE refresh_sessions \
             SET previous_jti = current_jti, current_jti = $3, rotated_at = $4, expires_at = $5 \
             WHERE id = $1 AND current_jti = $2 AND revoked_at IS NULL AND expires_at > $4",
        )
        .bind(id)
        .bind(expected_jti)
        .bind(new_jti)
        .bind(now)
        .bind(expires_at)
        .execute(&self.pool)
        .await
        .map_err(AppError::unexpected)?;
        Ok(result.rows_affected() > 0)
    }

    async fn revoke(&self, id: Uuid, now: OffsetDateTime) -> Result<(), AppError> {
        sqlx::query(
            "UPDATE refresh_sessions SET revoked_at = $2 WHERE id = $1 AND revoked_at IS NULL",
        )
        .bind(id)
        .bind(now)
        .execute(&self.pool)
        .await
        .map_err(AppError::unexpected)?;
        Ok(())
    }

    async fn is_live(&self, id: Uuid, user_id: i32, now: OffsetDateTime) -> Result<bool, AppError> {
        let live: Option<Uuid> = sqlx::query_scalar(
            "SELECT id FROM refresh_sessions \
             WHERE id = $1 AND user_id = $2 AND revoked_at IS NULL AND expires_at > $3",
        )
        .bind(id)
        .bind(user_id)
        .bind(now)
        .fetch_optional(&self.pool)
        .await
        .map_err(AppError::unexpected)?;
        Ok(live.is_some())
    }
}
