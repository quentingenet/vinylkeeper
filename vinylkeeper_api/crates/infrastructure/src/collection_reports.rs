//! Reports of abuse in public collections (app/repositories/collection_report_repository.py).
//! Python loads the collection, its owner and the member of a report with selectinload: here one
//! query joins them. The member is gone once the account is deleted, the owner never is (the
//! collection goes with the account).

use sqlx::{FromRow, PgPool};
use time::OffsetDateTime;
use vinylkeeper_application::collection_reports::{
    CollectionReportRepository, ReportableCollection,
};
use vinylkeeper_application::error::AppError;
use vinylkeeper_application::reports::ReportRepository;
use vinylkeeper_domain::reports::{
    CollectionReason, CollectionReport, ReportStatus, ReportedCollection,
};

use crate::reports::{ReportSql, inserted, parse_status, report_sql};

const SQL: ReportSql = report_sql!("collection_reports", "collection_id");

#[derive(Clone)]
pub struct PgCollectionReportRepository {
    pool: PgPool,
}

impl PgCollectionReportRepository {
    pub fn new(pool: PgPool) -> Self {
        Self { pool }
    }
}

#[derive(FromRow)]
struct ReportRow {
    id: i32,
    reason: String,
    comment: Option<String>,
    status: String,
    reporter: Option<String>,
    created_at: OffsetDateTime,
    resolved_at: Option<OffsetDateTime>,
    collection_id: i32,
    collection_name: String,
    description: Option<String>,
    is_public: bool,
    owner: String,
}

impl TryFrom<ReportRow> for CollectionReport {
    type Error = AppError;

    fn try_from(row: ReportRow) -> Result<Self, AppError> {
        // The CHECK constraint of the table allows nothing else
        let reason = CollectionReason::parse(&row.reason).ok_or_else(|| {
            AppError::unexpected(std::io::Error::other(format!(
                "unknown report reason {:?}",
                row.reason
            )))
        })?;
        Ok(Self {
            id: row.id,
            collection: ReportedCollection {
                id: row.collection_id,
                name: row.collection_name,
                description: row.description,
                is_public: row.is_public,
                owner: row.owner,
            },
            reason,
            comment: row.comment,
            status: parse_status(&row.status)?,
            reporter: row.reporter,
            created_at: row.created_at,
            resolved_at: row.resolved_at,
        })
    }
}

/// The query of a ReportRow followed by the given clauses, as a literal
macro_rules! report_query {
    ($clauses:literal) => {
        concat!(
            "SELECT r.id, r.reason, r.comment, r.status, u.username AS reporter, r.created_at, ",
            "r.resolved_at, c.id AS collection_id, c.name AS collection_name, c.description, ",
            "c.is_public, o.username AS owner ",
            "FROM collection_reports r ",
            "JOIN collections c ON c.id = r.collection_id ",
            "JOIN users o ON o.id = c.owner_id ",
            "LEFT JOIN users u ON u.id = r.user_id ",
            $clauses
        )
    };
}

impl ReportRepository for PgCollectionReportRepository {
    type Report = CollectionReport;

    async fn has_open_or_recent(
        &self,
        collection_id: i32,
        member_id: i32,
    ) -> Result<bool, AppError> {
        SQL.has_open_or_recent(&self.pool, collection_id, member_id)
            .await
    }

    async fn count_recent_by(&self, member_id: i32) -> Result<i64, AppError> {
        SQL.count_recent_by(&self.pool, member_id).await
    }

    async fn reports(
        &self,
        status: Option<ReportStatus>,
        limit: i64,
        offset: i64,
    ) -> Result<Vec<CollectionReport>, AppError> {
        let rows: Vec<ReportRow> = sqlx::query_as(report_query!(
            "WHERE ($1::text IS NULL OR r.status = $1) \
             ORDER BY CASE WHEN r.status = 'open' THEN 0 ELSE 1 END, \
                r.created_at DESC, r.id DESC \
             LIMIT $2 OFFSET $3"
        ))
        .bind(status.map(ReportStatus::as_str))
        .bind(limit)
        .bind(offset)
        .fetch_all(&self.pool)
        .await
        .map_err(AppError::unexpected)?;
        rows.into_iter().map(CollectionReport::try_from).collect()
    }

    async fn count(&self, status: Option<ReportStatus>) -> Result<i64, AppError> {
        SQL.count(&self.pool, status).await
    }

    async fn report(&self, id: i32) -> Result<Option<CollectionReport>, AppError> {
        let row: Option<ReportRow> = sqlx::query_as(report_query!("WHERE r.id = $1"))
            .bind(id)
            .fetch_optional(&self.pool)
            .await
            .map_err(AppError::unexpected)?;
        row.map(CollectionReport::try_from).transpose()
    }

    async fn state(&self, id: i32) -> Result<Option<(ReportStatus, i32)>, AppError> {
        SQL.state(&self.pool, id).await
    }

    async fn resolve_target(&self, collection_id: i32, admin_id: i32) -> Result<(), AppError> {
        SQL.resolve_target(&self.pool, collection_id, admin_id)
            .await
    }

    async fn dismiss(&self, id: i32, admin_id: i32) -> Result<(), AppError> {
        SQL.dismiss(&self.pool, id, admin_id).await
    }
}

#[derive(FromRow)]
struct CollectionRow {
    name: String,
    is_public: bool,
    owner_id: i32,
    owner_username: String,
}

impl CollectionReportRepository for PgCollectionReportRepository {
    async fn create(
        &self,
        collection_id: i32,
        member_id: i32,
        reason: CollectionReason,
        comment: Option<&str>,
    ) -> Result<bool, AppError> {
        let result = sqlx::query(
            "INSERT INTO collection_reports (collection_id, user_id, reason, comment) \
             VALUES ($1, $2, $3, $4)",
        )
        .bind(collection_id)
        .bind(member_id)
        .bind(reason.as_str())
        .bind(comment)
        .execute(&self.pool)
        .await;
        inserted(result)
    }

    async fn collection(&self, id: i32) -> Result<Option<ReportableCollection>, AppError> {
        let row: Option<CollectionRow> = sqlx::query_as(
            "SELECT c.name, c.is_public, c.owner_id, o.username AS owner_username \
             FROM collections c JOIN users o ON o.id = c.owner_id WHERE c.id = $1",
        )
        .bind(id)
        .fetch_optional(&self.pool)
        .await
        .map_err(AppError::unexpected)?;
        Ok(row.map(|row| ReportableCollection {
            name: row.name,
            is_public: row.is_public,
            owner_id: row.owner_id,
            owner_username: row.owner_username,
        }))
    }

    async fn make_private(&self, collection_id: i32, admin_id: i32) -> Result<(), AppError> {
        let mut tx = self.pool.begin().await.map_err(AppError::unexpected)?;
        // updated_at: the onupdate of the model, which SQLAlchemy adds to a bulk UPDATE too
        sqlx::query(
            "UPDATE collections SET is_public = false, updated_at = now() \
             WHERE id = $1 AND is_public IS true",
        )
        .bind(collection_id)
        .execute(&mut *tx)
        .await
        .map_err(AppError::unexpected)?;
        SQL.resolve_target(&mut *tx, collection_id, admin_id)
            .await?;
        tx.commit().await.map_err(AppError::unexpected)
    }
}
