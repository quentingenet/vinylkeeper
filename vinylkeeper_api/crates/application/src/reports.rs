//! What every kind of member report does the same way (app/services/report_service.py): one
//! open report per member and target, a daily quota, and the admin closing a report. The kind
//! of report says what is reported and in which words.

use std::future::Future;

use vinylkeeper_domain::reports::ReportStatus;

use crate::error::AppError;
use crate::offset;

/// The reports of one kind, whatever they target. Recent means within the last 24 hours.
pub trait ReportRepository: Send + Sync {
    type Report: Send;

    /// The member's report of this target is open, or was made within the window, closed or not
    fn has_open_or_recent(
        &self,
        target_id: i32,
        member_id: i32,
    ) -> impl Future<Output = Result<bool, AppError>> + Send;

    fn count_recent_by(&self, member_id: i32)
    -> impl Future<Output = Result<i64, AppError>> + Send;

    /// Open reports first, then newest first. None lists every status.
    fn reports(
        &self,
        status: Option<ReportStatus>,
        limit: i64,
        offset: i64,
    ) -> impl Future<Output = Result<Vec<Self::Report>, AppError>> + Send;

    fn count(
        &self,
        status: Option<ReportStatus>,
    ) -> impl Future<Output = Result<i64, AppError>> + Send;

    fn report(
        &self,
        id: i32,
    ) -> impl Future<Output = Result<Option<Self::Report>, AppError>> + Send;

    /// The status of a report and the id of its target
    fn state(
        &self,
        id: i32,
    ) -> impl Future<Output = Result<Option<(ReportStatus, i32)>, AppError>> + Send;

    /// Every open report of the target is resolved by the admin
    fn resolve_target(
        &self,
        target_id: i32,
        admin_id: i32,
    ) -> impl Future<Output = Result<(), AppError>> + Send;

    /// This report only, if still open
    fn dismiss(&self, id: i32, admin_id: i32) -> impl Future<Output = Result<(), AppError>> + Send;
}

/// What tells the kinds of report apart for a member
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ReportRules {
    pub max_per_day: i64,
    pub already_reported: &'static str,
    pub quota_exceeded: &'static str,
}

/// One page of reports, with the open ones counted whatever the status listed
#[derive(Debug, Clone, PartialEq)]
pub struct ReportPage<T> {
    pub items: Vec<T>,
    pub total: i64,
    pub page: i64,
    pub limit: i64,
    pub open_count: i64,
}

pub struct Reports<R> {
    repository: R,
    rules: ReportRules,
}

impl<R: ReportRepository> Reports<R> {
    pub fn new(repository: R, rules: ReportRules) -> Self {
        Self { repository, rules }
    }

    pub fn repository(&self) -> &R {
        &self.repository
    }

    /// One report per member and target a day at most, and a daily quota
    pub async fn ensure_can_report(&self, target_id: i32, member_id: i32) -> Result<(), AppError> {
        if self
            .repository
            .has_open_or_recent(target_id, member_id)
            .await?
        {
            return Err(self.already_reported());
        }
        if self.repository.count_recent_by(member_id).await? >= self.rules.max_per_day {
            return Err(AppError::QuotaExceeded(self.rules.quota_exceeded));
        }
        Ok(())
    }

    pub fn already_reported(&self) -> AppError {
        AppError::AlreadyReported(self.rules.already_reported)
    }

    pub async fn page(
        &self,
        status: Option<ReportStatus>,
        page: i64,
        limit: i64,
    ) -> Result<ReportPage<R::Report>, AppError> {
        let items = self
            .repository
            .reports(status, limit, offset(page, limit)?)
            .await?;
        Ok(ReportPage {
            items,
            total: self.repository.count(status).await?,
            page,
            limit,
            open_count: self.repository.count(Some(ReportStatus::Open)).await?,
        })
    }

    /// The target was dealt with: every open report of it is resolved
    pub async fn resolve(&self, id: i32, admin_id: i32) -> Result<R::Report, AppError> {
        let target_id = self.open_target(id).await?;
        self.repository.resolve_target(target_id, admin_id).await?;
        self.reloaded(id).await
    }

    /// Nothing was wrong: only this report is closed
    pub async fn dismiss(&self, id: i32, admin_id: i32) -> Result<R::Report, AppError> {
        self.open_target(id).await?;
        self.repository.dismiss(id, admin_id).await?;
        self.reloaded(id).await
    }

    /// The target of an open report
    pub async fn open_target(&self, id: i32) -> Result<i32, AppError> {
        match self.repository.state(id).await? {
            None => Err(AppError::ResourceNotFound {
                resource: "Report",
                id: i64::from(id),
            }),
            Some((ReportStatus::Open, target_id)) => Ok(target_id),
            Some((status, _)) => Err(AppError::InvalidState(format!(
                "This report is already {}.",
                status.as_str()
            ))),
        }
    }

    pub async fn reloaded(&self, id: i32) -> Result<R::Report, AppError> {
        self.repository.report(id).await?.ok_or_else(|| {
            AppError::unexpected(std::io::Error::other(format!("report {id} vanished")))
        })
    }
}
