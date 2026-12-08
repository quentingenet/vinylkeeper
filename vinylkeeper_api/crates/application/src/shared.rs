//! The share link of a public collection: anyone who has it sees the collection without an
//! account (get_shared_collection and get_shared_items of app/services/collection_service.py).
//! A visitor sees 40 % of the records and of the artists, at least 6, and the whole wishlist of
//! the owner: it is there for whoever wants to offer a record.

use vinylkeeper_domain::collections::{SharedCollection, SharedItem};

use crate::collections::{AddedOrder, CollectionRepository, works};
use crate::error::AppError;
use crate::offset;
use crate::wishlist::WishlistRepository;

pub const ITEMS_PER_PAGE: i64 = 10;
const MIN_VISIBLE_ITEMS: i64 = 6;

/// How many items of a list of `total` a visitor can see: 40 %, rounded up, and at least 6
pub fn visible_items(total: i64) -> i64 {
    ((total * 2 + 4) / 5).max(total.min(MIN_VISIBLE_ITEMS))
}

/// The lists of a shared collection
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SharedKind {
    Records,
    Artists,
    Wishlist,
}

impl SharedKind {
    /// records, artists or wishlist, exactly
    pub fn parse(kind: &str) -> Option<Self> {
        match kind {
            "records" => Some(Self::Records),
            "artists" => Some(Self::Artists),
            "wishlist" => Some(Self::Wishlist),
            _ => None,
        }
    }
}

/// What the link shows of the collection
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SharedSummary {
    pub collection: SharedCollection,
    pub records_count: i64,
    pub artists_count: i64,
    pub wishlist_count: i64,
    pub likes_count: i64,
    /// A cover for the preview of the link
    pub cover_url: Option<String>,
}

/// One page of a list, cut at what a visitor can see
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SharedPage {
    pub items: Vec<SharedItem>,
    pub total_count: i64,
    pub visible_count: i64,
    pub page: i64,
    pub total_pages: i64,
}

pub struct SharedCollectionService<C, W> {
    collections: C,
    wishlist: W,
}

impl<C, W> SharedCollectionService<C, W>
where
    C: CollectionRepository,
    W: WishlistRepository,
{
    pub fn new(collections: C, wishlist: W) -> Self {
        Self {
            collections,
            wishlist,
        }
    }

    pub async fn summary(&self, share_token: &str) -> Result<SharedSummary, AppError> {
        let collection = self.collection(share_token).await?;
        let id = collection.id;
        let records_count = self.collections.count_works(id).await?;
        let artists_count = self.collections.count_artists(id).await?;
        let wishlist_count = self.wishlist.count_cards(collection.owner_id, None).await?;
        let likes_count = self.collections.likes_count(id).await?;
        let cover_url = self
            .collections
            .preview_images(&[id], 1)
            .await?
            .remove(&id)
            .and_then(|covers| covers.into_iter().next());
        Ok(SharedSummary {
            collection,
            records_count,
            artists_count,
            wishlist_count,
            likes_count,
            cover_url,
        })
    }

    /// Last added first. A page past the last one visible gives that one, never more.
    pub async fn items(
        &self,
        share_token: &str,
        kind: SharedKind,
        page: i64,
    ) -> Result<SharedPage, AppError> {
        let collection = self.collection(share_token).await?;
        let total_count = self.count(&collection, kind).await?;
        let visible_count = match kind {
            SharedKind::Wishlist => total_count,
            SharedKind::Records | SharedKind::Artists => visible_items(total_count),
        };
        let total_pages = ((visible_count + ITEMS_PER_PAGE - 1) / ITEMS_PER_PAGE).max(1);
        let page = page.min(total_pages);
        let mut items = self.page(&collection, kind, page).await?;
        let shown = visible_count - (page - 1) * ITEMS_PER_PAGE;
        items.truncate(usize::try_from(shown).unwrap_or(0));
        Ok(SharedPage {
            items,
            total_count,
            visible_count,
            page,
            total_pages,
        })
    }

    /// A private collection is refused without a word about its content
    async fn collection(&self, share_token: &str) -> Result<SharedCollection, AppError> {
        let collection = self.collections.shared(share_token).await?.ok_or_else(|| {
            AppError::ResourceNotFoundByKey {
                resource: "Collection",
                key: share_token.to_owned(),
            }
        })?;
        if !collection.is_public {
            return Err(AppError::PrivateCollection);
        }
        Ok(collection)
    }

    async fn count(
        &self,
        collection: &SharedCollection,
        kind: SharedKind,
    ) -> Result<i64, AppError> {
        match kind {
            SharedKind::Records => self.collections.count_works(collection.id).await,
            SharedKind::Artists => self.collections.count_artists(collection.id).await,
            SharedKind::Wishlist => self.wishlist.count_cards(collection.owner_id, None).await,
        }
    }

    async fn page(
        &self,
        collection: &SharedCollection,
        kind: SharedKind,
        page: i64,
    ) -> Result<Vec<SharedItem>, AppError> {
        let offset = offset(page, ITEMS_PER_PAGE)?;
        match kind {
            SharedKind::Records => {
                let records = works(
                    &self.collections,
                    collection.id,
                    AddedOrder::Newest,
                    ITEMS_PER_PAGE,
                    offset,
                )
                .await?;
                Ok(records
                    .iter()
                    .map(|record| SharedItem {
                        title: record.first().title.clone(),
                        image_url: record.first().image_url.clone(),
                    })
                    .collect())
            }
            SharedKind::Artists => {
                let artists = self
                    .collections
                    .artists(collection.id, AddedOrder::Newest, ITEMS_PER_PAGE, offset)
                    .await?;
                Ok(artists
                    .into_iter()
                    .map(|artist| SharedItem {
                        title: artist.title,
                        image_url: artist.image_url,
                    })
                    .collect())
            }
            SharedKind::Wishlist => {
                self.wishlist
                    .first_items(collection.owner_id, ITEMS_PER_PAGE, offset)
                    .await
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_visitor_sees_two_fifths_and_at_least_six() {
        let seen: Vec<i64> = [0, 1, 6, 9, 15, 16, 30, 100].map(visible_items).to_vec();
        assert_eq!(seen, [0, 1, 6, 6, 6, 7, 12, 40]);
    }

    #[test]
    fn kinds_are_read_exactly() {
        assert_eq!(SharedKind::parse("wishlist"), Some(SharedKind::Wishlist));
        assert_eq!(SharedKind::parse("Records"), None);
        assert_eq!(SharedKind::parse("albums"), None);
    }
}
