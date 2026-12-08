//! The downloads of a member's collections and wishlist (ExportService and
//! WishlistExportService). The rows are made here, the file formats by the HTTP layer.

use std::future::Future;

use vinylkeeper_domain::exports::{
    Export, ExportedAlbum, ExportedArtist, ExportedCollection, ExportedWish,
};

use crate::collections::CollectionHead;
use crate::error::AppError;

pub trait ExportRepository: Send + Sync {
    fn collection(
        &self,
        collection_id: i32,
    ) -> impl Future<Output = Result<Option<CollectionHead>, AppError>> + Send;

    /// By title case ignored, so that the pressings of a record end up side by side
    fn albums(
        &self,
        collection_id: i32,
    ) -> impl Future<Output = Result<Vec<ExportedAlbum>, AppError>> + Send;

    /// Latest added first
    fn artists(
        &self,
        collection_id: i32,
    ) -> impl Future<Output = Result<Vec<ExportedArtist>, AppError>> + Send;

    /// Latest added first
    fn wishes(
        &self,
        member_id: i32,
    ) -> impl Future<Output = Result<Vec<ExportedWish>, AppError>> + Send;
}

pub struct ExportService<R> {
    repository: R,
}

impl<R: ExportRepository> ExportService<R> {
    pub fn new(repository: R) -> Self {
        Self { repository }
    }

    pub async fn collection_albums(
        &self,
        member_id: i32,
        collection_id: i32,
    ) -> Result<Export, AppError> {
        let collection = self.owned(member_id, collection_id).await?;
        let albums = self.repository.albums(collection_id).await?;
        Ok(Export::collection_albums(&collection, &albums))
    }

    pub async fn collection_artists(
        &self,
        member_id: i32,
        collection_id: i32,
    ) -> Result<Export, AppError> {
        let collection = self.owned(member_id, collection_id).await?;
        let artists = self.repository.artists(collection_id).await?;
        Ok(Export::collection_artists(&collection, &artists))
    }

    pub async fn wishlist(&self, member_id: i32, username: &str) -> Result<Export, AppError> {
        let wishes = self.repository.wishes(member_id).await?;
        Ok(Export::wishlist(username, &wishes))
    }

    /// Admins included, a member exports only their own collections
    async fn owned(
        &self,
        member_id: i32,
        collection_id: i32,
    ) -> Result<ExportedCollection, AppError> {
        let collection =
            self.repository
                .collection(collection_id)
                .await?
                .ok_or(AppError::ResourceNotFound {
                    resource: "Collection",
                    id: i64::from(collection_id),
                })?;
        if collection.owner_id != member_id {
            return Err(AppError::CollectionForbidden {
                message: "You can only export your own collections",
                collection_id,
            });
        }
        Ok(ExportedCollection {
            id: collection_id,
            name: collection.name,
        })
    }
}
