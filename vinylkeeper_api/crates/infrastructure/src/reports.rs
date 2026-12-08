//! The SQL every report table shares (app/repositories/report_repository.py). Each table only
//! changes its name and the column of its target, so the statements are written once in a macro
//! that builds them as literals: SQLx refuses SQL built at run time.

use sqlx::PgPool;
use sqlx::error::ErrorKind;
use vinylkeeper_application::error::AppError;
use vinylkeeper_domain::reports::ReportStatus;

/// The statements of one report table
pub(crate) struct ReportSql {
    open_or_recent: &'static str,
    count_recent_by: &'static str,
    count: &'static str,
    state: &'static str,
    resolve_target: &'static str,
    dismiss: &'static str,
}

/// The statements of the table `$table`, whose target is in `$target`. Recent means within the
/// last 24 hours (REPORT_WINDOW).
macro_rules! report_sql {
    ($table:literal, $target:literal) => {
        $crate::reports::ReportSql::new(
            concat!(
                "SELECT EXISTS (SELECT 1 FROM ",
                $table,
                " WHERE ",
                $target,
                " = $1 ",
                "AND user_id = $2 ",
                "AND (status = 'open' OR created_at > now() - interval '24 hours'))"
            ),
            concat!(
                "SELECT count(id) FROM ",
                $table,
                " ",
                "WHERE user_id = $1 AND created_at > now() - interval '24 hours'"
            ),
            concat!(
                "SELECT count(id) FROM ",
                $table,
                " WHERE ($1::text IS NULL OR status = $1)"
            ),
            concat!(
                "SELECT status, ",
                $target,
                " FROM ",
                $table,
                " WHERE id = $1"
            ),
            concat!(
                "UPDATE ",
                $table,
                " SET status = 'resolved', resolved_at = now(), ",
                "resolved_by_id = $2 WHERE ",
                $target,
                " = $1 AND status = 'open'"
            ),
            concat!(
                "UPDATE ",
                $table,
                " SET status = 'dismissed', resolved_at = now(), ",
                "resolved_by_id = $2 WHERE id = $1 AND status = 'open'"
            ),
        )
    };
}
pub(crate) use report_sql;

impl ReportSql {
    pub(crate) const fn new(
        open_or_recent: &'static str,
        count_recent_by: &'static str,
        count: &'static str,
        state: &'static str,
        resolve_target: &'static str,
        dismiss: &'static str,
    ) -> Self {
        Self {
            open_or_recent,
            count_recent_by,
            count,
            state,
            resolve_target,
            dismiss,
        }
    }

    pub(crate) async fn has_open_or_recent(
        &self,
        pool: &PgPool,
        target_id: i32,
        member_id: i32,
    ) -> Result<bool, AppError> {
        sqlx::query_scalar(self.open_or_recent)
            .bind(target_id)
            .bind(member_id)
            .fetch_one(pool)
            .await
            .map_err(AppError::unexpected)
    }

    pub(crate) async fn count_recent_by(
        &self,
        pool: &PgPool,
        member_id: i32,
    ) -> Result<i64, AppError> {
        sqlx::query_scalar(self.count_recent_by)
            .bind(member_id)
            .fetch_one(pool)
            .await
            .map_err(AppError::unexpected)
    }

    pub(crate) async fn count(
        &self,
        pool: &PgPool,
        status: Option<ReportStatus>,
    ) -> Result<i64, AppError> {
        sqlx::query_scalar(self.count)
            .bind(status.map(ReportStatus::as_str))
            .fetch_one(pool)
            .await
            .map_err(AppError::unexpected)
    }

    pub(crate) async fn state(
        &self,
        pool: &PgPool,
        id: i32,
    ) -> Result<Option<(ReportStatus, i32)>, AppError> {
        let row: Option<(String, i32)> = sqlx::query_as(self.state)
            .bind(id)
            .fetch_optional(pool)
            .await
            .map_err(AppError::unexpected)?;
        row.map(|(status, target_id)| Ok((parse_status(&status)?, target_id)))
            .transpose()
    }

    /// In the transaction of the caller, or on its own
    pub(crate) async fn resolve_target<'e>(
        &self,
        executor: impl sqlx::PgExecutor<'e>,
        target_id: i32,
        admin_id: i32,
    ) -> Result<(), AppError> {
        sqlx::query(self.resolve_target)
            .bind(target_id)
            .bind(admin_id)
            .execute(executor)
            .await
            .map_err(AppError::unexpected)?;
        Ok(())
    }

    pub(crate) async fn dismiss(
        &self,
        pool: &PgPool,
        id: i32,
        admin_id: i32,
    ) -> Result<(), AppError> {
        sqlx::query(self.dismiss)
            .bind(id)
            .bind(admin_id)
            .execute(pool)
            .await
            .map_err(AppError::unexpected)?;
        Ok(())
    }
}

/// The CHECK constraint of the tables allows nothing else
pub(crate) fn parse_status(name: &str) -> Result<ReportStatus, AppError> {
    ReportStatus::parse(name).ok_or_else(|| {
        AppError::unexpected(std::io::Error::other(format!(
            "unknown report status {name:?}"
        )))
    })
}

/// The result of an insert: false when a constraint refuses the row. Python catches any
/// IntegrityError, the unique open report among them.
pub(crate) fn inserted(
    result: Result<sqlx::postgres::PgQueryResult, sqlx::Error>,
) -> Result<bool, AppError> {
    match result {
        Ok(_) => Ok(true),
        Err(sqlx::Error::Database(error)) if !matches!(error.kind(), ErrorKind::Other) => Ok(false),
        Err(error) => Err(AppError::unexpected(error)),
    }
}
