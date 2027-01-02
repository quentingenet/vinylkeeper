//! The moderation requests (app/repositories/moderation_request_repository.py). Python loads
//! the spot, the member and the status of a request with selectinload: here one query joins
//! them, each foreign key being NOT NULL.

use sqlx::{FromRow, PgPool};
use time::OffsetDateTime;
use vinylkeeper_application::error::AppError;
use vinylkeeper_application::moderation::{DecisionOutcome, ModerationRepository};
use vinylkeeper_domain::atlas::PlaceType;
use vinylkeeper_domain::moderation::{
    Decision, ModeratedPlace, ModerationRequest, ModerationStats, ModerationStatus, Requester,
};
use vinylkeeper_domain::reports::{ReportCounts, ReportStats};

/// The counts of a report table
macro_rules! report_counts {
    ($table:literal) => {
        concat!(
            "SELECT count(*), count(*) FILTER (WHERE status = 'open'), ",
            "count(*) FILTER (WHERE status = 'resolved'), ",
            "count(*) FILTER (WHERE status = 'dismissed') FROM ",
            $table
        )
    };
}

#[derive(Clone)]
pub struct PgModerationRepository {
    pool: PgPool,
}

impl PgModerationRepository {
    pub fn new(pool: PgPool) -> Self {
        Self { pool }
    }
}

#[derive(FromRow)]
struct RequestRow {
    id: i32,
    status_id: i32,
    created_at: OffsetDateTime,
    submitted_at: OffsetDateTime,
    place_id: i32,
    place_name: String,
    city: String,
    country: String,
    description: Option<String>,
    address: String,
    source_url: Option<String>,
    place_type_id: i32,
    place_type_name: String,
    is_moderated: bool,
    is_valid: bool,
    place_updated_at: OffsetDateTime,
    username: String,
    user_uuid: String,
    status_name: String,
}

impl From<RequestRow> for ModerationRequest {
    fn from(row: RequestRow) -> Self {
        Self {
            id: row.id,
            created_at: row.created_at,
            submitted_at: row.submitted_at,
            place: ModeratedPlace {
                id: row.place_id,
                name: row.place_name,
                city: row.city,
                country: row.country,
                description: row.description,
                address: row.address,
                source_url: row.source_url,
                place_type: PlaceType {
                    id: row.place_type_id,
                    name: row.place_type_name,
                },
                is_moderated: row.is_moderated,
                is_valid: row.is_valid,
                updated_at: row.place_updated_at,
            },
            requester: Requester {
                username: row.username,
                user_uuid: row.user_uuid,
            },
            status: ModerationStatus {
                id: row.status_id,
                name: row.status_name,
            },
        }
    }
}

/// The query of a RequestRow followed by the given clauses, as a literal: SQLx refuses SQL built
/// at run time
macro_rules! request_query {
    ($clauses:literal) => {
        concat!(
            "SELECT mr.id, mr.status_id, mr.created_at, mr.submitted_at, mr.place_id, ",
            "p.name AS place_name, p.city, p.country, p.description, p.address, p.source_url, ",
            "p.place_type_id, pt.name AS place_type_name, p.is_moderated, p.is_valid, ",
            "p.updated_at AS place_updated_at, u.username, u.user_uuid::text AS user_uuid, ",
            "ms.name AS status_name ",
            "FROM moderation_requests mr ",
            "JOIN places p ON p.id = mr.place_id ",
            "JOIN place_types pt ON pt.id = p.place_type_id ",
            "JOIN users u ON u.id = mr.user_id ",
            "JOIN moderation_statuses ms ON ms.id = mr.status_id ",
            $clauses
        )
    };
}

async fn count(pool: &PgPool, sql: &'static str, status: &str) -> Result<i64, AppError> {
    sqlx::query_scalar(sql)
        .bind(status)
        .fetch_one(pool)
        .await
        .map_err(AppError::unexpected)
}

async fn count_reports(pool: &PgPool, sql: &'static str) -> Result<ReportCounts, AppError> {
    let (total, open, resolved, dismissed) = sqlx::query_as(sql)
        .fetch_one(pool)
        .await
        .map_err(AppError::unexpected)?;
    Ok(ReportCounts {
        total,
        open,
        resolved,
        dismissed,
    })
}

impl ModerationRepository for PgModerationRepository {
    async fn requests(
        &self,
        status_id: Option<i32>,
        limit: i64,
        offset: i64,
    ) -> Result<Vec<ModerationRequest>, AppError> {
        let rows: Vec<RequestRow> = sqlx::query_as(request_query!(
            "WHERE ($1::integer IS NULL OR mr.status_id = $1) \
             ORDER BY mr.created_at DESC LIMIT $2 OFFSET $3"
        ))
        .bind(status_id)
        .bind(limit)
        .bind(offset)
        .fetch_all(&self.pool)
        .await
        .map_err(AppError::unexpected)?;
        Ok(rows.into_iter().map(ModerationRequest::from).collect())
    }

    async fn count_with_status(&self, status_id: i32) -> Result<i64, AppError> {
        sqlx::query_scalar("SELECT count(id) FROM moderation_requests WHERE status_id = $1")
            .bind(status_id)
            .fetch_one(&self.pool)
            .await
            .map_err(AppError::unexpected)
    }

    async fn stats(&self) -> Result<ModerationStats, AppError> {
        const BY_STATUS: &str = "SELECT count(mr.id) FROM moderation_requests mr \
            JOIN moderation_statuses ms ON ms.id = mr.status_id WHERE ms.name = $1";
        const APPROVED: &str = "SELECT count(mr.id) FROM moderation_requests mr \
            JOIN moderation_statuses ms ON ms.id = mr.status_id \
            JOIN places p ON p.id = mr.place_id WHERE ms.name = $1 AND p.is_valid IS true";
        let total = sqlx::query_scalar("SELECT count(id) FROM moderation_requests")
            .fetch_one(&self.pool)
            .await
            .map_err(AppError::unexpected)?;
        Ok(ModerationStats {
            total,
            pending: count(&self.pool, BY_STATUS, "pending").await?,
            approved: count(&self.pool, APPROVED, "approved").await?,
            rejected: count(&self.pool, BY_STATUS, "rejected").await?,
        })
    }

    async fn report_stats(&self) -> Result<ReportStats, AppError> {
        Ok(ReportStats {
            places: count_reports(&self.pool, report_counts!("place_reports")).await?,
            collections: count_reports(&self.pool, report_counts!("collection_reports")).await?,
        })
    }

    async fn request(&self, id: i32) -> Result<Option<ModerationRequest>, AppError> {
        let row: Option<RequestRow> = sqlx::query_as(request_query!("WHERE mr.id = $1"))
            .bind(id)
            .fetch_optional(&self.pool)
            .await
            .map_err(AppError::unexpected)?;
        Ok(row.map(ModerationRequest::from))
    }

    async fn status_id(&self, name: &str) -> Result<Option<i32>, AppError> {
        sqlx::query_scalar("SELECT id FROM moderation_statuses WHERE name = $1")
            .bind(name)
            .fetch_optional(&self.pool)
            .await
            .map_err(AppError::unexpected)
    }

    async fn approval_recipient(&self, request_id: i32) -> Result<Option<String>, AppError> {
        // Only the request that created the spot: each edit opens a request of its own, and its
        // approval tells nobody. An admin is the admin role with the superuser flag, as
        // Member::is_admin.
        sqlx::query_scalar(
            "SELECT u.email FROM moderation_requests mr \
             JOIN users u ON u.id = mr.user_id \
             JOIN roles r ON r.id = u.role_id \
             WHERE mr.id = $1 \
               AND NOT (r.name = 'admin' AND u.is_superuser IS true) \
               AND NOT EXISTS ( \
                   SELECT 1 FROM moderation_requests earlier \
                   WHERE earlier.place_id = mr.place_id AND earlier.id < mr.id) \
               AND NOT EXISTS ( \
                   SELECT 1 FROM moderation_requests other \
                   JOIN moderation_statuses ms ON ms.id = other.status_id \
                   WHERE other.place_id = mr.place_id AND other.id <> mr.id \
                     AND ms.name = 'approved')",
        )
        .bind(request_id)
        .fetch_optional(&self.pool)
        .await
        .map_err(AppError::unexpected)
    }

    async fn decide(
        &self,
        request_id: i32,
        status_id: i32,
        place_id: i32,
        decision: Decision,
    ) -> Result<DecisionOutcome, AppError> {
        let mut tx = self.pool.begin().await.map_err(AppError::unexpected)?;
        sqlx::query("UPDATE moderation_requests SET status_id = $1 WHERE id = $2")
            .bind(status_id)
            .bind(request_id)
            .execute(&mut *tx)
            .await
            .map_err(AppError::unexpected)?;
        // Only a valid spot can be decided on. Locked, so a concurrent decision waits.
        let is_moderated: Option<bool> = sqlx::query_scalar(
            "SELECT is_moderated FROM places WHERE id = $1 AND is_valid IS true FOR UPDATE",
        )
        .bind(place_id)
        .fetch_optional(&mut *tx)
        .await
        .map_err(AppError::unexpected)?;
        let Some(is_moderated) = is_moderated else {
            // Dropping the transaction rolls the new status back
            return Ok(DecisionOutcome::SpotGone);
        };
        // SQLAlchemy writes nothing, updated_at included, when no value changes. A rejection
        // always changes is_valid.
        let statement = match decision {
            Decision::Approve if is_moderated => None,
            Decision::Approve => {
                Some("UPDATE places SET is_moderated = true, updated_at = now() WHERE id = $1")
            }
            Decision::Reject => Some(
                "UPDATE places SET is_moderated = false, is_valid = false, updated_at = now() \
                 WHERE id = $1",
            ),
        };
        if let Some(statement) = statement {
            sqlx::query(statement)
                .bind(place_id)
                .execute(&mut *tx)
                .await
                .map_err(AppError::unexpected)?;
        }
        tx.commit().await.map_err(AppError::unexpected)?;
        Ok(DecisionOutcome::Applied)
    }
}
