//! Members report abuse in a public collection of another member, and the admins check it from
//! the admin panel (app/services/collection_report_service.py).

use std::future::Future;

use vinylkeeper_domain::reports::{CollectionReason, CollectionReport};
use vinylkeeper_domain::user::Member;

use crate::error::AppError;
use crate::mail::{Mail, Mailer};
use crate::reports::{ReportRepository, ReportRules, Reports};

/// A member reports at most that many collections a day: enough for real abuse, not for spam
pub const RULES: ReportRules = ReportRules {
    max_per_day: 10,
    already_reported: "You already reported this collection: an admin will check it.",
    quota_exceeded: "You can report 10 collections a day. Please try again tomorrow.",
};

/// What decides whether a collection can be reported
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReportableCollection {
    pub name: String,
    pub is_public: bool,
    pub owner_id: i32,
    pub owner_username: String,
}

pub trait CollectionReportRepository: ReportRepository<Report = CollectionReport> {
    /// False when a constraint refuses the row: the same member reporting twice at once
    fn create(
        &self,
        collection_id: i32,
        member_id: i32,
        reason: CollectionReason,
        comment: Option<&str>,
    ) -> impl Future<Output = Result<bool, AppError>> + Send;

    fn collection(
        &self,
        id: i32,
    ) -> impl Future<Output = Result<Option<ReportableCollection>, AppError>> + Send;

    /// The collection leaves the community and its share link, and its open reports are
    /// resolved, in one transaction. Nothing changes on a collection already private.
    fn make_private(
        &self,
        collection_id: i32,
        admin_id: i32,
    ) -> impl Future<Output = Result<(), AppError>> + Send;
}

/// A report as the member sends it, validated like CollectionReportCreate
#[derive(Debug, Clone, PartialEq)]
pub struct NewCollectionReport {
    pub reason: CollectionReason,
    /// Stripped, None when blank
    pub comment: Option<String>,
}

/// What the admin mail says about a report
#[derive(Debug, Clone, PartialEq)]
pub struct CollectionNotice {
    pub collection_id: i32,
    pub collection_name: String,
    pub owner_username: String,
    pub reason: CollectionReason,
    pub username: String,
    pub user_email: String,
    pub comment: Option<String>,
}

pub struct CollectionReportService<R, M> {
    reports: Reports<R>,
    mailer: M,
    /// EMAIL_ADMIN, told of every report
    admin_email: String,
}

impl<R, M> CollectionReportService<R, M>
where
    R: CollectionReportRepository,
    M: Mailer,
{
    pub fn new(repository: R, mailer: M, admin_email: String) -> Self {
        Self {
            reports: Reports::new(repository, RULES),
            mailer,
            admin_email,
        }
    }

    pub fn reports(&self) -> &Reports<R> {
        &self.reports
    }

    /// A private collection is not shown to others: it cannot be reported, and its existence is
    /// not told. The mail for the admin is returned, to be sent after the response.
    pub async fn report(
        &self,
        member: &Member,
        collection_id: i32,
        report: &NewCollectionReport,
    ) -> Result<CollectionNotice, AppError> {
        let collection = self
            .reports
            .repository()
            .collection(collection_id)
            .await?
            .filter(|collection| collection.is_public)
            .ok_or(AppError::ResourceNotFound {
                resource: "Collection",
                id: i64::from(collection_id),
            })?;
        if collection.owner_id == member.id {
            return Err(AppError::InvalidInput(
                "You cannot report your own collection.".to_owned(),
            ));
        }
        self.reports
            .ensure_can_report(collection_id, member.id)
            .await?;
        let created = self
            .reports
            .repository()
            .create(
                collection_id,
                member.id,
                report.reason,
                report.comment.as_deref(),
            )
            .await?;
        if !created {
            return Err(self.reports.already_reported());
        }
        Ok(CollectionNotice {
            collection_id,
            collection_name: collection.name,
            owner_username: collection.owner_username,
            reason: report.reason,
            username: member.username.clone(),
            user_email: member.email.clone(),
            comment: report.comment.clone(),
        })
    }

    /// Never fails: the report is saved and the response gone
    pub async fn notify_admin(&self, notice: &CollectionNotice) {
        let mail = Mail::CollectionReported {
            collection_id: notice.collection_id,
            collection_name: &notice.collection_name,
            owner_username: &notice.owner_username,
            reason: notice.reason,
            username: &notice.username,
            user_email: &notice.user_email,
            comment: notice.comment.as_deref(),
        };
        if !self.mailer.send(&self.admin_email, mail).await {
            tracing::warn!(
                "Report email could not be sent for collection_id={}",
                notice.collection_id
            );
        }
    }

    /// The abuse is real: the collection leaves the community and its share link stops working
    /// at once. Every open report of it is resolved. Its owner keeps it, and can make it public
    /// again.
    pub async fn make_private(
        &self,
        report_id: i32,
        admin_id: i32,
    ) -> Result<CollectionReport, AppError> {
        let collection_id = self.reports.open_target(report_id).await?;
        self.reports
            .repository()
            .make_private(collection_id, admin_id)
            .await?;
        self.reports.reloaded(report_id).await
    }
}
