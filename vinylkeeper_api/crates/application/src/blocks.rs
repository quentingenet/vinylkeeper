//! A member blocks another member. Neither sees the public collections, additions and likes of
//! the other from then on. The blocked member is not told; the admins see the blocks in the
//! admin panel.

use std::future::Future;

use time::OffsetDateTime;

use crate::error::AppError;

/// A member the viewer blocked, as the settings list it
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BlockedMember {
    pub username: String,
    pub user_uuid: String,
    pub blocked_at: OffsetDateTime,
}

/// A block, as the admin panel lists it
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MemberBlock {
    pub blocker_username: String,
    pub blocked_username: String,
    pub blocked_at: OffsetDateTime,
}

/// The admin panel lists the latest blocks only
pub const ADMIN_LIST_LIMIT: i64 = 200;

pub trait BlockRepository: Send + Sync {
    /// The id of the member with this UUID
    fn member_id(
        &self,
        user_uuid: &str,
    ) -> impl Future<Output = Result<Option<i32>, AppError>> + Send;

    /// Blocking twice keeps the first block. The likes between the two members are removed.
    fn block(
        &self,
        blocker_id: i32,
        blocked_id: i32,
    ) -> impl Future<Output = Result<(), AppError>> + Send;

    fn unblock(
        &self,
        blocker_id: i32,
        blocked_id: i32,
    ) -> impl Future<Output = Result<(), AppError>> + Send;

    /// The members this one blocked, latest first
    fn blocked_by(
        &self,
        blocker_id: i32,
    ) -> impl Future<Output = Result<Vec<BlockedMember>, AppError>> + Send;

    /// The latest blocks of all members
    fn latest(&self, limit: i64)
    -> impl Future<Output = Result<Vec<MemberBlock>, AppError>> + Send;
}

pub struct BlockService<R> {
    repository: R,
}

impl<R: BlockRepository> BlockService<R> {
    pub fn new(repository: R) -> Self {
        Self { repository }
    }

    pub async fn block(&self, member_id: i32, user_uuid: &str) -> Result<(), AppError> {
        let blocked_id = self.member(user_uuid).await?;
        if blocked_id == member_id {
            return Err(AppError::InvalidRequest(
                "You cannot block yourself".to_owned(),
            ));
        }
        self.repository.block(member_id, blocked_id).await
    }

    /// Unblocking a member who is not blocked changes nothing
    pub async fn unblock(&self, member_id: i32, user_uuid: &str) -> Result<(), AppError> {
        let blocked_id = self.member(user_uuid).await?;
        self.repository.unblock(member_id, blocked_id).await
    }

    pub async fn blocked_by(&self, member_id: i32) -> Result<Vec<BlockedMember>, AppError> {
        self.repository.blocked_by(member_id).await
    }

    pub async fn latest(&self) -> Result<Vec<MemberBlock>, AppError> {
        self.repository.latest(ADMIN_LIST_LIMIT).await
    }

    async fn member(&self, user_uuid: &str) -> Result<i32, AppError> {
        self.repository
            .member_id(user_uuid)
            .await?
            .ok_or_else(|| AppError::ResourceNotFoundByKey {
                resource: "User",
                key: user_uuid.to_owned(),
            })
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;

    use super::*;

    const ME: i32 = 1;
    const OTHER: i32 = 2;
    const OTHER_UUID: &str = "00000000-0000-4000-8000-000000000002";
    const ME_UUID: &str = "00000000-0000-4000-8000-000000000001";

    #[derive(Default)]
    struct FakeBlocks {
        pairs: Mutex<Vec<(i32, i32)>>,
    }

    impl BlockRepository for FakeBlocks {
        async fn member_id(&self, user_uuid: &str) -> Result<Option<i32>, AppError> {
            Ok(match user_uuid {
                ME_UUID => Some(ME),
                OTHER_UUID => Some(OTHER),
                _ => None,
            })
        }

        async fn block(&self, blocker_id: i32, blocked_id: i32) -> Result<(), AppError> {
            let mut pairs = self.pairs.lock().unwrap();
            if !pairs.contains(&(blocker_id, blocked_id)) {
                pairs.push((blocker_id, blocked_id));
            }
            Ok(())
        }

        async fn unblock(&self, blocker_id: i32, blocked_id: i32) -> Result<(), AppError> {
            self.pairs
                .lock()
                .unwrap()
                .retain(|pair| *pair != (blocker_id, blocked_id));
            Ok(())
        }

        async fn blocked_by(&self, _: i32) -> Result<Vec<BlockedMember>, AppError> {
            Ok(Vec::new())
        }

        async fn latest(&self, _: i64) -> Result<Vec<MemberBlock>, AppError> {
            Ok(Vec::new())
        }
    }

    #[tokio::test]
    async fn a_member_blocks_and_unblocks_another_once() {
        let service = BlockService::new(FakeBlocks::default());
        service.block(ME, OTHER_UUID).await.unwrap();
        service.block(ME, OTHER_UUID).await.unwrap();
        assert_eq!(*service.repository.pairs.lock().unwrap(), [(ME, OTHER)]);
        service.unblock(ME, OTHER_UUID).await.unwrap();
        service.unblock(ME, OTHER_UUID).await.unwrap();
        assert!(service.repository.pairs.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn nobody_blocks_themselves_or_an_unknown_member() {
        let service = BlockService::new(FakeBlocks::default());
        assert!(matches!(
            service.block(ME, ME_UUID).await,
            Err(AppError::InvalidRequest(_))
        ));
        assert!(matches!(
            service
                .block(ME, "00000000-0000-4000-8000-000000000009")
                .await,
            Err(AppError::ResourceNotFoundByKey { .. })
        ));
        assert!(service.repository.pairs.lock().unwrap().is_empty());
    }
}
