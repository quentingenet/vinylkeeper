//! The blocks between members (table user_blocks), and the filter the community queries share

use sqlx::{FromRow, PgPool};
use time::OffsetDateTime;
use vinylkeeper_application::blocks::{BlockRepository, BlockedMember, MemberBlock};
use vinylkeeper_application::error::AppError;

/// True when the other member shows to the viewer: neither blocked the other, and the account of
/// the other is not disabled. A macro, so that queries stay literals: give the
/// SQL of the viewer and of the other member, such as `visible_member!("$1", "c.owner_id")`.
macro_rules! visible_member {
    ($viewer:literal, $other:literal) => {
        concat!(
            "(NOT EXISTS (SELECT 1 FROM user_blocks ub WHERE (ub.blocker_id = ",
            $viewer,
            " AND ub.blocked_id = ",
            $other,
            ") OR (ub.blocker_id = ",
            $other,
            " AND ub.blocked_id = ",
            $viewer,
            ")) AND EXISTS (SELECT 1 FROM users vm WHERE vm.id = ",
            $other,
            " AND vm.is_active)) "
        )
    };
}
pub(crate) use visible_member;

#[derive(Clone)]
pub struct PgBlockRepository {
    pool: PgPool,
}

impl PgBlockRepository {
    pub fn new(pool: PgPool) -> Self {
        Self { pool }
    }
}

#[derive(FromRow)]
struct BlockedRow {
    username: String,
    user_uuid: String,
    created_at: OffsetDateTime,
}

#[derive(FromRow)]
struct BlockRow {
    blocker: String,
    blocked: String,
    created_at: OffsetDateTime,
}

impl BlockRepository for PgBlockRepository {
    async fn member_id(&self, user_uuid: &str) -> Result<Option<i32>, AppError> {
        sqlx::query_scalar("SELECT id FROM users WHERE user_uuid = $1::uuid")
            .bind(user_uuid)
            .fetch_optional(&self.pool)
            .await
            .map_err(AppError::unexpected)
    }

    /// The likes either member gave a collection of the other go with the block
    async fn block(&self, blocker_id: i32, blocked_id: i32) -> Result<(), AppError> {
        let mut tx = self.pool.begin().await.map_err(AppError::unexpected)?;
        sqlx::query(
            "INSERT INTO user_blocks (blocker_id, blocked_id) VALUES ($1, $2) \
             ON CONFLICT DO NOTHING",
        )
        .bind(blocker_id)
        .bind(blocked_id)
        .execute(&mut *tx)
        .await
        .map_err(AppError::unexpected)?;
        sqlx::query(
            "DELETE FROM likes l USING collections c WHERE c.id = l.collection_id \
             AND ((l.user_id = $1 AND c.owner_id = $2) OR (l.user_id = $2 AND c.owner_id = $1))",
        )
        .bind(blocker_id)
        .bind(blocked_id)
        .execute(&mut *tx)
        .await
        .map_err(AppError::unexpected)?;
        tx.commit().await.map_err(AppError::unexpected)
    }

    async fn unblock(&self, blocker_id: i32, blocked_id: i32) -> Result<(), AppError> {
        sqlx::query("DELETE FROM user_blocks WHERE blocker_id = $1 AND blocked_id = $2")
            .bind(blocker_id)
            .bind(blocked_id)
            .execute(&self.pool)
            .await
            .map_err(AppError::unexpected)?;
        Ok(())
    }

    async fn blocked_by(&self, blocker_id: i32) -> Result<Vec<BlockedMember>, AppError> {
        let rows: Vec<BlockedRow> = sqlx::query_as(
            "SELECT u.username, u.user_uuid::text AS user_uuid, ub.created_at \
             FROM user_blocks ub JOIN users u ON u.id = ub.blocked_id \
             WHERE ub.blocker_id = $1 ORDER BY ub.created_at DESC, u.username",
        )
        .bind(blocker_id)
        .fetch_all(&self.pool)
        .await
        .map_err(AppError::unexpected)?;
        Ok(rows
            .into_iter()
            .map(|row| BlockedMember {
                username: row.username,
                user_uuid: row.user_uuid,
                blocked_at: row.created_at,
            })
            .collect())
    }

    async fn latest(&self, limit: i64) -> Result<Vec<MemberBlock>, AppError> {
        let rows: Vec<BlockRow> = sqlx::query_as(
            "SELECT blocker.username AS blocker, blocked.username AS blocked, ub.created_at \
             FROM user_blocks ub \
             JOIN users blocker ON blocker.id = ub.blocker_id \
             JOIN users blocked ON blocked.id = ub.blocked_id \
             ORDER BY ub.created_at DESC, ub.blocker_id, ub.blocked_id LIMIT $1",
        )
        .bind(limit)
        .fetch_all(&self.pool)
        .await
        .map_err(AppError::unexpected)?;
        Ok(rows
            .into_iter()
            .map(|row| MemberBlock {
                blocker_username: row.blocker,
                blocked_username: row.blocked,
                blocked_at: row.created_at,
            })
            .collect())
    }
}
