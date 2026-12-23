//! Spinning now (app/services/spinning_now_service.py): plain SQL over the enriched albums of the
//! member's own collections, or of the community, no external call.

use std::future::Future;

use vinylkeeper_domain::spinning::{
    CollectionCount, EraCount, LabelCount, MoodCount, Shuffle, SpinningAlbum, SpinningFilters,
    SpinningScope,
};

use crate::error::AppError;

/// The filters a member can pick from, only values that have albums in the scope. The
/// collections are the member's own whatever the scope: the front names the scope after them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SpinningOptions {
    pub total_albums: i64,
    pub moods: Vec<MoodCount>,
    pub eras: Vec<EraCount>,
    pub genres: Vec<LabelCount>,
    pub collections: Vec<CollectionCount>,
}

/// The counts are of works: the pressings of a record are one record to play. For the member's
/// own scope, empty `collections` mean every collection of the member; the community ignores them.
pub trait SpinningNowRepository: Send + Sync {
    fn count_albums(
        &self,
        member_id: i32,
        scope: SpinningScope,
        collections: &[i32],
    ) -> impl Future<Output = Result<i64, AppError>> + Send;

    /// Most albums first, then by name
    fn moods(
        &self,
        member_id: i32,
        scope: SpinningScope,
        collections: &[i32],
    ) -> impl Future<Output = Result<Vec<MoodCount>, AppError>> + Send;

    /// By decade of the original year, or of the pressing year without one
    fn eras(
        &self,
        member_id: i32,
        scope: SpinningScope,
        collections: &[i32],
    ) -> impl Future<Output = Result<Vec<EraCount>, AppError>> + Send;

    /// Most albums first, then by name
    fn genres(
        &self,
        member_id: i32,
        scope: SpinningScope,
        collections: &[i32],
    ) -> impl Future<Output = Result<Vec<LabelCount>, AppError>> + Send;

    /// The member's collections that hold albums, by name
    fn collections(
        &self,
        member_id: i32,
    ) -> impl Future<Output = Result<Vec<CollectionCount>, AppError>> + Send;

    fn count_matching(
        &self,
        member_id: i32,
        filters: &SpinningFilters,
    ) -> impl Future<Output = Result<i64, AppError>> + Send;

    /// Albums matching, at random or one page of a shuffle, with their moods and the member's
    /// own collections holding their work
    fn pick(
        &self,
        member_id: i32,
        filters: &SpinningFilters,
        limit: i64,
        shuffle: Option<&Shuffle>,
    ) -> impl Future<Output = Result<Vec<SpinningAlbum>, AppError>> + Send;
}

pub struct SpinningNowService<R> {
    repository: R,
}

impl<R: SpinningNowRepository> SpinningNowService<R> {
    pub fn new(repository: R) -> Self {
        Self { repository }
    }

    pub async fn options(
        &self,
        member_id: i32,
        scope: SpinningScope,
    ) -> Result<SpinningOptions, AppError> {
        let repository = &self.repository;
        Ok(SpinningOptions {
            total_albums: repository.count_albums(member_id, scope, &[]).await?,
            moods: repository.moods(member_id, scope, &[]).await?,
            eras: repository.eras(member_id, scope, &[]).await?,
            genres: repository.genres(member_id, scope, &[]).await?,
            collections: repository.collections(member_id).await?,
        })
    }

    /// The number of albums matching, and some of them: at random, or the page of the shuffle
    pub async fn pick(
        &self,
        member_id: i32,
        filters: SpinningFilters,
        limit: i64,
        shuffle: Option<Shuffle>,
    ) -> Result<(i64, Vec<SpinningAlbum>), AppError> {
        // The ids go to the database as int4, as asyncpg sends them: beyond, a bare 500
        if let Some(id) = filters
            .collection_ids
            .iter()
            .find(|id| i32::try_from(**id).is_err())
        {
            return Err(AppError::unexpected(std::io::Error::other(format!(
                "invalid input for query argument: {id} (value out of int32 range)"
            ))));
        }
        let total = self.repository.count_matching(member_id, &filters).await?;
        let albums = if total > 0 {
            self.repository
                .pick(member_id, &filters, limit, shuffle.as_ref())
                .await?
        } else {
            Vec::new()
        };
        Ok((total, albums))
    }
}
