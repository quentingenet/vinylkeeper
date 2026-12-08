//! The Vinyl Atlas (app/services/atlas_service.py).

use std::collections::HashMap;
use std::future::Future;

use vinylkeeper_domain::atlas::{MapPlace, Place, PlaceType, PublicPlace};

use crate::error::AppError;

/// Likes of one spot. `liked_by_viewer` is false without a viewer.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct PlaceLikes {
    pub count: i64,
    pub liked_by_viewer: bool,
}

pub trait AtlasRepository: Send + Sync {
    /// Valid and moderated spots that have coordinates
    fn map_places(&self) -> impl Future<Output = Result<Vec<MapPlace>, AppError>> + Send;

    /// Valid and moderated spots of a city, sorted by name
    fn places_by_location(
        &self,
        country: &str,
        city: &str,
    ) -> impl Future<Output = Result<Vec<Place>, AppError>> + Send;

    /// Likes of the given spots. A spot without likes may be missing from the map.
    fn likes(
        &self,
        viewer_id: Option<i32>,
        place_ids: &[i32],
    ) -> impl Future<Output = Result<HashMap<i32, PlaceLikes>, AppError>> + Send;

    fn place_types(&self) -> impl Future<Output = Result<Vec<PlaceType>, AppError>> + Send;

    /// The name of a valid and moderated spot, the only ones members can like
    fn moderated_place_name(
        &self,
        place_id: i32,
    ) -> impl Future<Output = Result<Option<String>, AppError>> + Send;

    /// False when the member already liked the spot
    fn add_like(
        &self,
        member_id: i32,
        place_id: i32,
    ) -> impl Future<Output = Result<bool, AppError>> + Send;

    /// False when there was no like to remove
    fn remove_like(
        &self,
        member_id: i32,
        place_id: i32,
    ) -> impl Future<Output = Result<bool, AppError>> + Send;
}

/// The outcome of a like or an unlike, which is never an error when repeated
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LikeChange {
    /// As stored, untrimmed
    pub place_name: String,
    /// False when the spot was already liked, or already not liked
    pub changed: bool,
    pub likes_count: i64,
}

pub struct AtlasService<R> {
    repository: R,
}

impl<R: AtlasRepository> AtlasService<R> {
    pub fn new(repository: R) -> Self {
        Self { repository }
    }

    pub async fn map_places(&self) -> Result<Vec<MapPlace>, AppError> {
        self.repository.map_places().await
    }

    pub async fn place_types(&self) -> Result<Vec<PlaceType>, AppError> {
        self.repository.place_types().await
    }

    pub async fn like(&self, member_id: i32, place_id: i32) -> Result<LikeChange, AppError> {
        let place_name = self.moderated_place_name(place_id).await?;
        // The unique constraint settles two likes sent at once
        let changed = self.repository.add_like(member_id, place_id).await?;
        self.like_change(place_name, changed, place_id).await
    }

    pub async fn unlike(&self, member_id: i32, place_id: i32) -> Result<LikeChange, AppError> {
        let place_name = self.moderated_place_name(place_id).await?;
        let changed = self.repository.remove_like(member_id, place_id).await?;
        self.like_change(place_name, changed, place_id).await
    }

    async fn moderated_place_name(&self, place_id: i32) -> Result<String, AppError> {
        self.repository
            .moderated_place_name(place_id)
            .await?
            .ok_or(AppError::ResourceNotFound {
                resource: "Spot",
                id: i64::from(place_id),
            })
    }

    async fn like_change(
        &self,
        place_name: String,
        changed: bool,
        place_id: i32,
    ) -> Result<LikeChange, AppError> {
        let likes = self.repository.likes(None, &[place_id]).await?;
        Ok(LikeChange {
            place_name,
            changed,
            likes_count: likes.get(&place_id).map_or(0, |likes| likes.count),
        })
    }

    /// The spots of a city for the map popup. A spot the public schema refuses is logged and left
    /// out, as in the Python backend.
    pub async fn places_by_location(
        &self,
        country: &str,
        city: &str,
        viewer_id: Option<i32>,
    ) -> Result<Vec<PublicPlace>, AppError> {
        let places = self.repository.places_by_location(country, city).await?;
        if places.is_empty() {
            return Ok(Vec::new());
        }
        let ids: Vec<i32> = places.iter().map(|place| place.id).collect();
        let likes = self.repository.likes(viewer_id, &ids).await?;
        let public = places
            .into_iter()
            .filter_map(|place| {
                let id = place.id;
                let place_likes = likes.get(&id).copied().unwrap_or_default();
                let is_liked = viewer_id.is_some() && place_likes.liked_by_viewer;
                PublicPlace::new(place, place_likes.count, is_liked)
                    .inspect_err(|error| {
                        tracing::error!("Error building response for place {id}: {error}");
                    })
                    .ok()
            })
            .collect();
        Ok(public)
    }
}
