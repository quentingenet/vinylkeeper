//! What the admins do with the accounts: list them, disable and enable them, delete them.
//!
//! A disabled account cannot log in, its open sessions are refused, and its collections, wishlist
//! and additions are hidden from everybody (see visible_member! in the infrastructure). Nothing is
//! erased: enabled again, it is as it was. Its email and username stay taken meanwhile.

use std::future::Future;

use time::OffsetDateTime;

use crate::credentials::CredentialRepository;
use crate::error::AppError;
use crate::offset;

/// An account as the admin panel lists it, without its email
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ManagedMember {
    pub username: String,
    pub user_uuid: String,
    pub is_active: bool,
    pub is_admin: bool,
    pub collections_count: i64,
    pub public_collections_count: i64,
    pub created_at: OffsetDateTime,
    pub last_seen_at: Option<OffsetDateTime>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MemberPage {
    pub items: Vec<ManagedMember>,
    pub total: i64,
    pub page: i64,
    pub limit: i64,
    pub total_pages: i64,
}

/// The account an admin acts on
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Target {
    pub id: i32,
    pub username: String,
    pub is_admin: bool,
}

/// What the podiums of the admin panel rank the members by
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Ranking {
    /// Logins through the form, number_of_connections: a restored session does not count
    Logins,
    /// As the dashboard counts them: works, without the collections saved from other members
    Albums,
    Artists,
    /// Spots suggested for the Atlas, whatever the decision
    Spots,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RankedMember {
    pub username: String,
    pub user_uuid: String,
    pub score: i64,
}

/// The first members of a ranking, and the total of all members. Admins count in neither.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Podium {
    pub total: i64,
    pub members: Vec<RankedMember>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TopMembers {
    pub logins: Podium,
    pub albums: Podium,
    pub artists: Podium,
    pub spots: Podium,
}

const PODIUM_SIZE: i64 = 5;

pub trait MemberAdminRepository: Send + Sync {
    /// The accounts whose username holds the text, all of them when it is empty: the disabled
    /// ones first, then the newest
    fn members(
        &self,
        search: &str,
        limit: i64,
        offset: i64,
    ) -> impl Future<Output = Result<Vec<ManagedMember>, AppError>> + Send;

    fn count_members(&self, search: &str) -> impl Future<Output = Result<i64, AppError>> + Send;

    /// Highest score first, the members without any left out
    fn podium(
        &self,
        ranking: Ranking,
        size: i64,
    ) -> impl Future<Output = Result<Podium, AppError>> + Send;

    fn target(
        &self,
        user_uuid: &str,
    ) -> impl Future<Output = Result<Option<Target>, AppError>> + Send;

    fn set_active(
        &self,
        id: i32,
        is_active: bool,
    ) -> impl Future<Output = Result<(), AppError>> + Send;
}

pub struct MemberAdminService<R> {
    members: R,
}

impl<R: MemberAdminRepository + CredentialRepository> MemberAdminService<R> {
    pub fn new(members: R) -> Self {
        Self { members }
    }

    pub async fn members(
        &self,
        search: &str,
        page: i64,
        limit: i64,
    ) -> Result<MemberPage, AppError> {
        let items = self
            .members
            .members(search, limit, offset(page, limit)?)
            .await?;
        let total = self.members.count_members(search).await?;
        Ok(MemberPage {
            items,
            total,
            page,
            limit,
            total_pages: ((total + limit - 1) / limit).max(1),
        })
    }

    pub async fn top(&self) -> Result<TopMembers, AppError> {
        let podium = |ranking| self.members.podium(ranking, PODIUM_SIZE);
        Ok(TopMembers {
            logins: podium(Ranking::Logins).await?,
            albums: podium(Ranking::Albums).await?,
            artists: podium(Ranking::Artists).await?,
            spots: podium(Ranking::Spots).await?,
        })
    }

    /// Returns the username, for the activity log
    pub async fn set_active(&self, user_uuid: &str, is_active: bool) -> Result<String, AppError> {
        let target = self.target(user_uuid).await?;
        self.members.set_active(target.id, is_active).await?;
        Ok(target.username)
    }

    /// As when members delete their own account. Returns the username, for the activity log.
    pub async fn delete(&self, user_uuid: &str) -> Result<String, AppError> {
        let target = self.target(user_uuid).await?;
        if !self.members.delete(target.id).await? {
            return Err(not_found(user_uuid));
        }
        Ok(target.username)
    }

    /// Admins are out of reach, oneself included: nobody locks the admin panel by mistake
    async fn target(&self, user_uuid: &str) -> Result<Target, AppError> {
        let target = self
            .members
            .target(user_uuid)
            .await?
            .ok_or_else(|| not_found(user_uuid))?;
        if target.is_admin {
            return Err(AppError::Forbidden(
                "The account of an admin cannot be disabled or deleted here",
            ));
        }
        Ok(target)
    }
}

fn not_found(user_uuid: &str) -> AppError {
    AppError::ResourceNotFoundByKey {
        resource: "User",
        key: user_uuid.to_owned(),
    }
}
