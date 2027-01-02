//! What admins do with the requests opened by suggested and edited spots
//! (app/services/moderation_service.py)

use std::future::Future;

use vinylkeeper_domain::moderation::{Decision, ModerationRequest, ModerationStats};
use vinylkeeper_domain::reports::ReportStats;

use crate::error::AppError;
use crate::mail::{Mail, Mailer};
use crate::offset;

/// What a decision found when it reached the spot
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DecisionOutcome {
    Applied,
    /// The spot was removed since: nothing is written
    SpotGone,
}

pub trait ModerationRepository: Send + Sync {
    /// Newest first, all statuses or one
    fn requests(
        &self,
        status_id: Option<i32>,
        limit: i64,
        offset: i64,
    ) -> impl Future<Output = Result<Vec<ModerationRequest>, AppError>> + Send;

    fn count_with_status(
        &self,
        status_id: i32,
    ) -> impl Future<Output = Result<i64, AppError>> + Send;

    fn stats(&self) -> impl Future<Output = Result<ModerationStats, AppError>> + Send;

    fn report_stats(&self) -> impl Future<Output = Result<ReportStats, AppError>> + Send;

    fn request(
        &self,
        id: i32,
    ) -> impl Future<Output = Result<Option<ModerationRequest>, AppError>> + Send;

    fn status_id(&self, name: &str) -> impl Future<Output = Result<Option<i32>, AppError>> + Send;

    /// The address to tell of an approval: the member who suggested the spot, for the request that
    /// created it only. None for the request of an edit, for a spot already published by another
    /// request, and for a spot suggested by an admin.
    fn approval_recipient(
        &self,
        request_id: i32,
    ) -> impl Future<Output = Result<Option<String>, AppError>> + Send;

    /// The new status of the request and the change of its valid spot, in one transaction
    fn decide(
        &self,
        request_id: i32,
        status_id: i32,
        place_id: i32,
        decision: Decision,
    ) -> impl Future<Output = Result<DecisionOutcome, AppError>> + Send;
}

/// One page of requests. `total_pages` is at least 1, even with nothing to show.
#[derive(Debug, Clone, PartialEq)]
pub struct RequestPage {
    pub items: Vec<ModerationRequest>,
    pub total: i64,
    pub page: i64,
    pub limit: i64,
    pub total_pages: i64,
}

/// What the mail of an approval says: the spot, and the member who suggested it
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Approval {
    pub request_id: i32,
    pub place_name: String,
    pub city: String,
    pub country: String,
    pub username: String,
    pub user_email: String,
}

pub struct ModerationService<R, M> {
    repository: R,
    mailer: M,
}

impl<R: ModerationRepository, M: Mailer> ModerationService<R, M> {
    pub fn new(repository: R, mailer: M) -> Self {
        Self { repository, mailer }
    }

    /// Every request, with the counts by status
    pub async fn all(
        &self,
        page: i64,
        limit: i64,
    ) -> Result<(RequestPage, ModerationStats), AppError> {
        let items = self
            .repository
            .requests(None, limit, offset(page, limit)?)
            .await?;
        let stats = self.repository.stats().await?;
        Ok((paged(items, stats.total, page, limit), stats))
    }

    pub async fn pending(&self, page: i64, limit: i64) -> Result<RequestPage, AppError> {
        let status_id = self
            .repository
            .status_id("pending")
            .await?
            .ok_or(AppError::PendingStatusMissing)?;
        let items = self
            .repository
            .requests(Some(status_id), limit, offset(page, limit)?)
            .await?;
        let total = self.repository.count_with_status(status_id).await?;
        Ok(paged(items, total, page, limit))
    }

    /// The counts of the requests, then those of the members' reports
    pub async fn stats(&self) -> Result<(ModerationStats, ReportStats), AppError> {
        let requests = self.repository.stats().await?;
        Ok((requests, self.repository.report_stats().await?))
    }

    pub async fn request(&self, id: i32) -> Result<ModerationRequest, AppError> {
        self.repository
            .request(id)
            .await?
            .ok_or(AppError::ResourceNotFound {
                resource: "ModerationRequest",
                id: i64::from(id),
            })
    }

    /// Approving publishes the spot, rejecting removes it. A spot removed since cannot be
    /// decided on: 404, and the request keeps its status.
    ///
    /// The mail of an approval is returned, to be sent after the response. A request approved
    /// again, the request of an edit and a spot suggested by an admin tell nobody.
    pub async fn decide(
        &self,
        id: i32,
        decision: Decision,
    ) -> Result<(ModerationRequest, Option<Approval>), AppError> {
        let request = self.request(id).await?;
        let first_approval =
            decision == Decision::Approve && request.status.name != Decision::Approve.status_name();
        let status_id = self
            .repository
            .status_id(decision.status_name())
            .await?
            .ok_or_else(|| AppError::InvalidRequest("Invalid moderation status".to_owned()))?;
        let place_id = request.place.id;
        match self
            .repository
            .decide(id, status_id, place_id, decision)
            .await?
        {
            DecisionOutcome::Applied => {
                let decided = self.request(id).await?;
                let user_email = if first_approval {
                    self.repository.approval_recipient(id).await?
                } else {
                    None
                };
                let approval = user_email.map(|user_email| Approval {
                    request_id: id,
                    place_name: decided.place.name.clone(),
                    city: decided.place.city.clone(),
                    country: decided.place.country.clone(),
                    username: decided.requester.username.clone(),
                    user_email,
                });
                Ok((decided, approval))
            }
            DecisionOutcome::SpotGone => Err(AppError::ResourceNotFound {
                resource: "Spot",
                id: i64::from(place_id),
            }),
        }
    }
}

impl<R, M: Mailer> ModerationService<R, M> {
    /// Never fails: the decision is saved and the response gone
    pub async fn notify_approval(&self, approval: &Approval) {
        let mail = Mail::AtlasSpotApproved {
            username: &approval.username,
            place_name: &approval.place_name,
            city: &approval.city,
            country: &approval.country,
        };
        if !self.mailer.send(&approval.user_email, mail).await {
            tracing::warn!(
                "Spot approval email could not be sent for request_id={}",
                approval.request_id
            );
        }
    }
}

fn paged(items: Vec<ModerationRequest>, total: i64, page: i64, limit: i64) -> RequestPage {
    let pages = (total + limit - 1) / limit;
    RequestPage {
        items,
        total,
        page,
        limit,
        total_pages: pages.max(1),
    }
}
