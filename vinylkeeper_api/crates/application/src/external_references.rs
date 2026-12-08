//! Discogs records added to a collection (app/services/external_reference_service.py): an album
//! or an artist picked in a search, and the pressings of a work the member already owns.

use std::future::Future;

use time::OffsetDateTime;
use vinylkeeper_domain::discogs::{DiscogsReference, EntityKind};
use vinylkeeper_domain::records::OwnedPressing;
use vinylkeeper_domain::unicode::is_decimal;

use crate::collection_edits::CopyData;
use crate::collections::CollectionHead;
use crate::error::AppError;

/// The choices sent with an album. The condition holds the keys sent with a value: null is the
/// same as absent here.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct AlbumChoices {
    pub condition: CopyData,
    /// The pressing details were shown when the release was picked
    pub pressing_confirmed: bool,
    /// Already in the collection: another copy with the condition, instead of updating the first
    pub add_copy: bool,
}

/// An artist of the collection after an add
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CollectedArtist {
    pub artist_id: i32,
    /// When it first came into the collection
    pub added_at: OffsetDateTime,
    pub is_new: bool,
}

/// A wish about to move to a collection. Its reference carries the stored title and cover, empty
/// when missing, and its own source.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WishToMove {
    pub owner_id: i32,
    pub source_id: i32,
    pub reference: DiscogsReference,
}

/// A wish that went to a collection
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MovedWish {
    pub collection_id: i32,
    pub collection_name: String,
    pub reference: DiscogsReference,
    /// An album there already got one more copy; an artist there already is left as it is
    pub already_in_collection: bool,
}

pub trait ExternalReferenceRepository: Send + Sync {
    fn collection(
        &self,
        collection_id: i32,
    ) -> impl Future<Output = Result<Option<CollectionHead>, AppError>> + Send;

    /// Records the album when it is not known yet and puts it in the collection with its first
    /// copy. Already there: another copy when asked, otherwise the condition goes to its first
    /// copy; a pressing confirmed stays so. True when the album came into the collection.
    fn add_album(
        &self,
        collection_id: i32,
        reference: &DiscogsReference,
        choices: &AlbumChoices,
    ) -> impl Future<Output = Result<bool, AppError>> + Send;

    /// Records the artist when it is not known yet and puts it in the collection. Already there,
    /// only its updated_at moves.
    fn add_artist(
        &self,
        collection_id: i32,
        reference: &DiscogsReference,
    ) -> impl Future<Output = Result<CollectedArtist, AppError>> + Send;

    fn wish(
        &self,
        wish_id: i32,
    ) -> impl Future<Output = Result<Option<WishToMove>, AppError>> + Send;

    /// In one transaction: the album or artist recorded when unknown, put in the collection (an
    /// album with one more copy, its pressing confirmed when asked; an artist only when absent),
    /// then the wish removed. True when it came into the collection.
    fn move_wish(
        &self,
        wish_id: i32,
        wish: &WishToMove,
        collection_id: i32,
        pressing_confirmed: bool,
    ) -> impl Future<Output = Result<bool, AppError>> + Send;

    /// The albums of the member's collections that are this release or, with a master, another
    /// pressing of it: by collection name, then first added first
    fn owned_pressings(
        &self,
        member_id: i32,
        external_id: &str,
        master_id: Option<&str>,
    ) -> impl Future<Output = Result<Vec<OwnedPressing>, AppError>> + Send;
}

/// The outcome of an add, as the response tells it
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AddedToCollection {
    pub collection_name: String,
    /// The collection id for an album (its row has no id of its own), the artist id otherwise
    pub item_id: i32,
    /// The collection's creation for an album, the artist's arrival in it otherwise
    pub created_at: OffsetDateTime,
    pub outcome: AddOutcome,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AddOutcome {
    Added,
    AlreadyThere,
    /// Another copy of an album already in the collection
    CopyAdded,
}

pub struct ExternalReferenceService<R> {
    repository: R,
}

impl<R: ExternalReferenceRepository> ExternalReferenceService<R> {
    pub fn new(repository: R) -> Self {
        Self { repository }
    }

    /// The album choices are ignored for an artist
    pub async fn add_to_collection(
        &self,
        member_id: i32,
        collection_id: i32,
        reference: &DiscogsReference,
        choices: &AlbumChoices,
    ) -> Result<AddedToCollection, AppError> {
        let collection = self.owned(member_id, collection_id).await?;
        let (item_id, created_at, outcome) = match reference.kind {
            EntityKind::Album => {
                let added = self
                    .repository
                    .add_album(collection_id, reference, choices)
                    .await?;
                let outcome = match (added, choices.add_copy) {
                    (true, _) => AddOutcome::Added,
                    (false, true) => AddOutcome::CopyAdded,
                    (false, false) => AddOutcome::AlreadyThere,
                };
                (collection_id, collection.created_at, outcome)
            }
            EntityKind::Artist => {
                let artist = self.repository.add_artist(collection_id, reference).await?;
                let outcome = if artist.is_new {
                    AddOutcome::Added
                } else {
                    AddOutcome::AlreadyThere
                };
                (artist.artist_id, artist.added_at, outcome)
            }
        };
        Ok(AddedToCollection {
            collection_name: collection.name,
            item_id,
            created_at,
            outcome,
        })
    }

    /// The member got a wanted record, or wants an artist in a collection: into the collection,
    /// out of the wishlist. Without a sure pressing, the record waits there to be confirmed or
    /// replaced.
    /// The collection id of the body has no upper bound: one beyond the integer columns fails
    /// where Python reaches the database, after the wish is found
    pub async fn move_wish(
        &self,
        member_id: i32,
        wish_id: i32,
        collection_id: i64,
        pressing_confirmed: bool,
    ) -> Result<MovedWish, AppError> {
        let wish = self
            .repository
            .wish(wish_id)
            .await?
            .filter(|wish| wish.owner_id == member_id)
            .ok_or(AppError::ResourceNotFound {
                resource: "Wishlist item",
                id: i64::from(wish_id),
            })?;
        let collection_id = i32::try_from(collection_id).map_err(AppError::unexpected)?;
        let collection = self.owned(member_id, collection_id).await?;
        // AlbumCreate and ArtistCreate take digits only (`^\d+$`): Python fails on any other
        // stored id, a bare 500
        let id = &wish.reference.external_id;
        if id.is_empty() || !id.chars().all(is_decimal) {
            return Err(AppError::unexpected(std::io::Error::other(format!(
                "validation failed: the external id {id} of wish {wish_id} is not numeric"
            ))));
        }
        let added = self
            .repository
            .move_wish(wish_id, &wish, collection_id, pressing_confirmed)
            .await?;
        Ok(MovedWish {
            collection_id,
            collection_name: collection.name,
            reference: wish.reference,
            already_in_collection: !added,
        })
    }

    pub async fn owned_pressings(
        &self,
        member_id: i32,
        external_id: &str,
        master_id: Option<&str>,
    ) -> Result<Vec<OwnedPressing>, AppError> {
        self.repository
            .owned_pressings(member_id, external_id, master_id)
            .await
    }

    async fn owned(&self, member_id: i32, collection_id: i32) -> Result<CollectionHead, AppError> {
        let collection =
            self.repository
                .collection(collection_id)
                .await?
                .ok_or(AppError::ResourceNotFound {
                    resource: "Collection",
                    id: i64::from(collection_id),
                })?;
        if collection.owner_id != member_id {
            return Err(AppError::NotCollectionOwner { collection_id });
        }
        Ok(collection)
    }
}
