//! What admins do with the requests opened by suggested and edited spots
//! (app/services/moderation_service.py)

use std::future::Future;

use vinylkeeper_domain::moderation::{Decision, ModerationRequest, ModerationStats};

use crate::error::AppError;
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

    fn request(
        &self,
        id: i32,
    ) -> impl Future<Output = Result<Option<ModerationRequest>, AppError>> + Send;

    fn status_id(&self, name: &str) -> impl Future<Output = Result<Option<i32>, AppError>> + Send;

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

pub struct ModerationService<R> {
    repository: R,
}

impl<R: ModerationRepository> ModerationService<R> {
    pub fn new(repository: R) -> Self {
        Self { repository }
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

    pub async fn stats(&self) -> Result<ModerationStats, AppError> {
        self.repository.stats().await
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
    pub async fn decide(&self, id: i32, decision: Decision) -> Result<ModerationRequest, AppError> {
        let request = self.request(id).await?;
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
            DecisionOutcome::Applied => self.request(id).await,
            DecisionOutcome::SpotGone => Err(AppError::ResourceNotFound {
                resource: "Spot",
                id: i64::from(place_id),
            }),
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
