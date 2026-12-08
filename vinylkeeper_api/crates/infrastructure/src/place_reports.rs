//! Reports of wrong information on Atlas spots (app/repositories/place_report_repository.py and
//! report_repository.py). Python loads the spot, its type and the member of a report with
//! selectinload: here one query joins them. The member is gone once the account is deleted.

use sqlx::{FromRow, PgPool};
use time::OffsetDateTime;
use vinylkeeper_application::error::AppError;
use vinylkeeper_application::place_reports::PlaceReportRepository;
use vinylkeeper_application::reports::ReportRepository;
use vinylkeeper_domain::atlas::PlaceType;
use vinylkeeper_domain::moderation::ModeratedPlace;
use vinylkeeper_domain::reports::{PlaceIssue, PlaceReport, ReportStatus};

use crate::reports::{ReportSql, inserted, parse_status, report_sql};

const SQL: ReportSql = report_sql!("place_reports", "place_id");

#[derive(Clone)]
pub struct PgPlaceReportRepository {
    pool: PgPool,
}

impl PgPlaceReportRepository {
    pub fn new(pool: PgPool) -> Self {
        Self { pool }
    }
}

#[derive(FromRow)]
struct PlaceRow {
    place_id: i32,
    place_name: String,
    address: String,
    city: String,
    country: String,
    description: Option<String>,
    source_url: Option<String>,
    place_type_id: i32,
    place_type_name: String,
    is_valid: bool,
    is_moderated: bool,
    place_updated_at: OffsetDateTime,
}

#[derive(FromRow)]
struct ReportRow {
    id: i32,
    issues: Vec<String>,
    comment: Option<String>,
    status: String,
    reporter: Option<String>,
    created_at: OffsetDateTime,
    resolved_at: Option<OffsetDateTime>,
    #[sqlx(flatten)]
    place: PlaceRow,
}

impl From<PlaceRow> for ModeratedPlace {
    fn from(row: PlaceRow) -> Self {
        Self {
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
        }
    }
}

impl TryFrom<ReportRow> for PlaceReport {
    type Error = AppError;

    fn try_from(row: ReportRow) -> Result<Self, AppError> {
        let status = parse_status(&row.status)?;
        Ok(Self {
            id: row.id,
            place: row.place.into(),
            issues: row.issues,
            comment: row.comment,
            status,
            reporter: row.reporter,
            created_at: row.created_at,
            resolved_at: row.resolved_at,
        })
    }
}

/// The columns of a spot, as a literal: SQLx refuses SQL built at run time
macro_rules! place_columns {
    () => {
        concat!(
            "p.id AS place_id, p.name AS place_name, p.address, p.city, p.country, ",
            "p.description, p.source_url, p.place_type_id, pt.name AS place_type_name, ",
            "p.is_valid, p.is_moderated, p.updated_at AS place_updated_at "
        )
    };
}

/// The query of a ReportRow followed by the given clauses
macro_rules! report_query {
    ($clauses:literal) => {
        concat!(
            "SELECT r.id, r.issues::text[] AS issues, r.comment, r.status, ",
            "u.username AS reporter, r.created_at, r.resolved_at, ",
            place_columns!(),
            "FROM place_reports r ",
            "JOIN places p ON p.id = r.place_id ",
            "JOIN place_types pt ON pt.id = p.place_type_id ",
            "LEFT JOIN users u ON u.id = r.user_id ",
            $clauses
        )
    };
}

fn reports(rows: Vec<ReportRow>) -> Result<Vec<PlaceReport>, AppError> {
    rows.into_iter().map(PlaceReport::try_from).collect()
}

impl ReportRepository for PgPlaceReportRepository {
    type Report = PlaceReport;

    async fn has_open_or_recent(&self, place_id: i32, member_id: i32) -> Result<bool, AppError> {
        SQL.has_open_or_recent(&self.pool, place_id, member_id)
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
    ) -> Result<Vec<PlaceReport>, AppError> {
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
        reports(rows)
    }

    async fn count(&self, status: Option<ReportStatus>) -> Result<i64, AppError> {
        SQL.count(&self.pool, status).await
    }

    async fn report(&self, id: i32) -> Result<Option<PlaceReport>, AppError> {
        let row: Option<ReportRow> = sqlx::query_as(report_query!("WHERE r.id = $1"))
            .bind(id)
            .fetch_optional(&self.pool)
            .await
            .map_err(AppError::unexpected)?;
        row.map(PlaceReport::try_from).transpose()
    }

    async fn state(&self, id: i32) -> Result<Option<(ReportStatus, i32)>, AppError> {
        SQL.state(&self.pool, id).await
    }

    async fn resolve_target(&self, place_id: i32, admin_id: i32) -> Result<(), AppError> {
        SQL.resolve_target(&self.pool, place_id, admin_id).await
    }

    async fn dismiss(&self, id: i32, admin_id: i32) -> Result<(), AppError> {
        SQL.dismiss(&self.pool, id, admin_id).await
    }
}

impl PlaceReportRepository for PgPlaceReportRepository {
    async fn create(
        &self,
        place_id: i32,
        member_id: i32,
        issues: &[PlaceIssue],
        comment: Option<&str>,
    ) -> Result<bool, AppError> {
        let issues: Vec<&str> = issues.iter().map(|issue| issue.as_str()).collect();
        let inserted_row = sqlx::query(
            "INSERT INTO place_reports (place_id, user_id, issues, comment) \
             VALUES ($1, $2, $3::varchar[], $4)",
        )
        .bind(place_id)
        .bind(member_id)
        .bind(issues)
        .bind(comment)
        .execute(&self.pool)
        .await;
        inserted(inserted_row)
    }

    async fn place(&self, id: i32) -> Result<Option<ModeratedPlace>, AppError> {
        let row: Option<PlaceRow> = sqlx::query_as(concat!(
            "SELECT ",
            place_columns!(),
            "FROM places p JOIN place_types pt ON pt.id = p.place_type_id ",
            "WHERE p.id = $1 AND p.is_valid IS true"
        ))
        .bind(id)
        .fetch_optional(&self.pool)
        .await
        .map_err(AppError::unexpected)?;
        Ok(row.map(ModeratedPlace::from))
    }

    async fn remove_place(&self, id: i32, admin_id: i32) -> Result<bool, AppError> {
        let mut tx = self.pool.begin().await.map_err(AppError::unexpected)?;
        let removed = sqlx::query(
            "UPDATE places SET is_valid = false, updated_at = now() \
             WHERE id = $1 AND is_valid IS true",
        )
        .bind(id)
        .execute(&mut *tx)
        .await
        .map_err(AppError::unexpected)?;
        if removed.rows_affected() == 0 {
            return Ok(false);
        }
        SQL.resolve_target(&mut *tx, id, admin_id).await?;
        tx.commit().await.map_err(AppError::unexpected)?;
        Ok(true)
    }
}
