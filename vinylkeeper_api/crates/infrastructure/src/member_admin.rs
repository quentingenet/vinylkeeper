//! The accounts as the admins manage them

use sqlx::FromRow;
use time::OffsetDateTime;
use vinylkeeper_application::error::AppError;
use vinylkeeper_application::member_admin::{
    ManagedMember, MemberAdminRepository, Podium, RankedMember, Ranking, Target,
};
use vinylkeeper_domain::user::ADMIN_ROLE;

use crate::members::PgMemberRepository;
use crate::works::work_key;

/// A podium from the scores of the members, given as a query of (member id, score). $1 is the
/// admin role, $2 the number of members. The total is that of every score, not of the podium.
macro_rules! podium_query {
    ($($scores:expr),+ $(,)?) => {
        concat!(
            "SELECT u.username, u.user_uuid::text, s.score, ",
            "(sum(s.score) OVER ())::bigint AS total ",
            "FROM (", $($scores),+, ") AS s (member_id, score) ",
            "JOIN users u ON u.id = s.member_id JOIN roles r ON r.id = u.role_id ",
            "WHERE s.score > 0 AND NOT (r.name = $1 AND u.is_superuser) ",
            "ORDER BY s.score DESC, u.username LIMIT $2"
        )
    };
}

const LOGINS: &str = podium_query!("SELECT id, number_of_connections::bigint FROM users");
const ALBUMS: &str = podium_query!(
    "SELECT c.owner_id, count(DISTINCT (ca.collection_id, ",
    work_key!(),
    ")) FROM collection_album ca JOIN collections c ON c.id = ca.collection_id ",
    "JOIN albums a ON a.id = ca.album_id ",
    "WHERE c.saved_from_collection_id IS NULL GROUP BY c.owner_id",
);
const ARTISTS: &str = podium_query!(
    "SELECT c.owner_id, count(DISTINCT cr.artist_id) FROM collection_artist cr ",
    "JOIN collections c ON c.id = cr.collection_id GROUP BY c.owner_id",
);
const SPOTS: &str = podium_query!(
    "SELECT submitted_by_id, count(*) FROM places ",
    "WHERE submitted_by_id IS NOT NULL GROUP BY submitted_by_id",
);

#[derive(FromRow)]
struct ManagedRow {
    username: String,
    user_uuid: String,
    is_active: bool,
    is_admin: bool,
    collections_count: i64,
    public_collections_count: i64,
    created_at: OffsetDateTime,
    last_seen_at: Option<OffsetDateTime>,
}

impl MemberAdminRepository for PgMemberRepository {
    async fn members(
        &self,
        search: &str,
        limit: i64,
        offset: i64,
    ) -> Result<Vec<ManagedMember>, AppError> {
        // strpos: the % and _ of the search are plain characters
        let rows: Vec<ManagedRow> = sqlx::query_as(
            "SELECT u.username, u.user_uuid::text AS user_uuid, u.is_active, \
                 (r.name = $4 AND u.is_superuser) AS is_admin, \
                 (SELECT count(*) FROM collections c WHERE c.owner_id = u.id) \
                     AS collections_count, \
                 (SELECT count(*) FROM collections c WHERE c.owner_id = u.id AND c.is_public) \
                     AS public_collections_count, \
                 u.created_at, u.last_seen_at \
             FROM users u JOIN roles r ON r.id = u.role_id \
             WHERE $1 = '' OR strpos(lower(u.username), lower($1)) > 0 \
             ORDER BY u.is_active, u.created_at DESC, u.id DESC LIMIT $2 OFFSET $3",
        )
        .bind(search)
        .bind(limit)
        .bind(offset)
        .bind(ADMIN_ROLE)
        .fetch_all(self.pool())
        .await
        .map_err(AppError::unexpected)?;
        Ok(rows
            .into_iter()
            .map(|row| ManagedMember {
                username: row.username,
                user_uuid: row.user_uuid,
                is_active: row.is_active,
                is_admin: row.is_admin,
                collections_count: row.collections_count,
                public_collections_count: row.public_collections_count,
                created_at: row.created_at,
                last_seen_at: row.last_seen_at,
            })
            .collect())
    }

    async fn count_members(&self, search: &str) -> Result<i64, AppError> {
        sqlx::query_scalar(
            "SELECT count(*) FROM users \
             WHERE $1 = '' OR strpos(lower(username), lower($1)) > 0",
        )
        .bind(search)
        .fetch_one(self.pool())
        .await
        .map_err(AppError::unexpected)
    }

    async fn podium(&self, ranking: Ranking, size: i64) -> Result<Podium, AppError> {
        let sql = match ranking {
            Ranking::Logins => LOGINS,
            Ranking::Albums => ALBUMS,
            Ranking::Artists => ARTISTS,
            Ranking::Spots => SPOTS,
        };
        let rows: Vec<(String, String, i64, i64)> = sqlx::query_as(sql)
            .bind(ADMIN_ROLE)
            .bind(size)
            .fetch_all(self.pool())
            .await
            .map_err(AppError::unexpected)?;
        Ok(Podium {
            total: rows.first().map_or(0, |row| row.3),
            members: rows
                .into_iter()
                .map(|(username, user_uuid, score, _)| RankedMember {
                    username,
                    user_uuid,
                    score,
                })
                .collect(),
        })
    }

    async fn target(&self, user_uuid: &str) -> Result<Option<Target>, AppError> {
        let row: Option<(i32, String, bool)> = sqlx::query_as(
            "SELECT u.id, u.username, (r.name = $2 AND u.is_superuser) \
             FROM users u JOIN roles r ON r.id = u.role_id WHERE u.user_uuid = $1::uuid",
        )
        .bind(user_uuid)
        .bind(ADMIN_ROLE)
        .fetch_optional(self.pool())
        .await
        .map_err(AppError::unexpected)?;
        Ok(row.map(|(id, username, is_admin)| Target {
            id,
            username,
            is_admin,
        }))
    }

    async fn set_active(&self, id: i32, is_active: bool) -> Result<(), AppError> {
        sqlx::query("UPDATE users SET is_active = $2 WHERE id = $1")
            .bind(id)
            .bind(is_active)
            .execute(self.pool())
            .await
            .map_err(AppError::unexpected)?;
        Ok(())
    }
}
