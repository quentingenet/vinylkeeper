//! Spinning now (app/services/spinning_now_service.py): plain SQL over the enriched albums of the
//! member's own collections, no external call.

use std::future::Future;

use vinylkeeper_domain::spinning::{
    CollectionCount, EraCount, LabelCount, MoodCount, SpinningAlbum, SpinningFilters,
};

use crate::error::AppError;

/// The filters a member can pick from, only values that have albums
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SpinningOptions {
    pub total_albums: i64,
    pub moods: Vec<MoodCount>,
    pub eras: Vec<EraCount>,
    pub genres: Vec<LabelCount>,
    pub collections: Vec<CollectionCount>,
}

/// The counts are of works: the pressings of a record are one record to play. An empty scope
/// means every collection of the member.
pub trait SpinningNowRepository: Send + Sync {
    fn count_albums(
        &self,
        member_id: i32,
        scope: &[i32],
    ) -> impl Future<Output = Result<i64, AppError>> + Send;

    /// Most albums first, then by name
    fn moods(
        &self,
        member_id: i32,
        scope: &[i32],
    ) -> impl Future<Output = Result<Vec<MoodCount>, AppError>> + Send;

    /// By decade of the original year, or of the pressing year without one
    fn eras(
        &self,
        member_id: i32,
        scope: &[i32],
    ) -> impl Future<Output = Result<Vec<EraCount>, AppError>> + Send;

    /// Most albums first, then by name
    fn genres(
        &self,
        member_id: i32,
        scope: &[i32],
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

    /// Random albums matching, with their moods and the member's collections holding their work
    fn pick(
        &self,
        member_id: i32,
        filters: &SpinningFilters,
        limit: i64,
    ) -> impl Future<Output = Result<Vec<SpinningAlbum>, AppError>> + Send;
}

pub struct SpinningNowService<R> {
    repository: R,
}

impl<R: SpinningNowRepository> SpinningNowService<R> {
    pub fn new(repository: R) -> Self {
        Self { repository }
    }

    pub async fn options(&self, member_id: i32) -> Result<SpinningOptions, AppError> {
        let repository = &self.repository;
        Ok(SpinningOptions {
            total_albums: repository.count_albums(member_id, &[]).await?,
            moods: repository.moods(member_id, &[]).await?,
            eras: repository.eras(member_id, &[]).await?,
            genres: repository.genres(member_id, &[]).await?,
            collections: repository.collections(member_id).await?,
        })
    }

    /// The number of albums matching, and some of them at random
    pub async fn pick(
        &self,
        member_id: i32,
        filters: SpinningFilters,
        limit: i64,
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
            self.repository.pick(member_id, &filters, limit).await?
        } else {
            Vec::new()
        };
        Ok((total, albums))
    }
}
