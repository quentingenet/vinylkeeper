//! The wishlist of a member (app/services/wishlist_service.py and the wishlist reads of
//! app/endpoints/external_references.py). Its works are grouped as in the collections: the
//! pressings of one Discogs master are one card. An artist, or an album not known yet, is a card
//! of its own. A member sees the wishlist of another one who has at least one public collection.

use std::future::Future;

use vinylkeeper_domain::collections::SharedItem;
use vinylkeeper_domain::discogs::{DiscogsReference, EntityKind, SOURCE};
use vinylkeeper_domain::text::python_strip;
use vinylkeeper_domain::wishlist::{ShownWish, Wish, WishlistCard};

use crate::collections::{AddedOrder, Page};
use crate::error::AppError;
use crate::offset;

pub trait WishlistRepository: Send + Sync {
    /// The id of the member with this user_uuid, active or not
    fn member_by_uuid(
        &self,
        user_uuid: &str,
    ) -> impl Future<Output = Result<Option<i32>, AppError>> + Send;

    /// The member has a public collection, and neither they nor the viewer blocked the other
    fn shows_wishlist_to(
        &self,
        member_id: i32,
        viewer_id: i32,
    ) -> impl Future<Output = Result<bool, AppError>> + Send;

    /// The member who wants it
    fn owner_of(&self, wish_id: i32) -> impl Future<Output = Result<Option<i32>, AppError>> + Send;

    fn wish(&self, wish_id: i32) -> impl Future<Output = Result<Option<Wish>, AppError>> + Send;

    /// The member's wish of this album or artist, whatever its source
    fn wish_for(
        &self,
        member_id: i32,
        external_id: &str,
        kind: EntityKind,
    ) -> impl Future<Output = Result<Option<Wish>, AppError>> + Send;

    /// Records the album or artist when it is not known yet, then the wish, both under the
    /// clean title. None when the member already has it: a concurrent request added it first.
    fn add(
        &self,
        member_id: i32,
        reference: &DiscogsReference,
    ) -> impl Future<Output = Result<Option<Wish>, AppError>> + Send;

    /// False when the member has no wish with this id
    fn remove(
        &self,
        member_id: i32,
        wish_id: i32,
    ) -> impl Future<Output = Result<bool, AppError>> + Send;

    /// The cards of the wishlist whose wish title contains the search, as ILIKE reads it: `%`
    /// and `_` are wildcards there, as in the Python backend
    fn count_cards(
        &self,
        member_id: i32,
        search: Option<&str>,
    ) -> impl Future<Output = Result<i64, AppError>> + Send;

    /// One page of cards. Newest: by their last wish added; oldest: by their first one.
    fn cards(
        &self,
        member_id: i32,
        search: Option<&str>,
        order: AddedOrder,
        limit: i64,
        offset: i64,
    ) -> impl Future<Output = Result<Vec<WishlistCard>, AppError>> + Send;

    /// One page of works, by their last wish added, latest first. Each shows the title of its
    /// first album added (the wish's own title when the album has none) and the cover of that
    /// wish.
    fn first_items(
        &self,
        member_id: i32,
        limit: i64,
        offset: i64,
    ) -> impl Future<Output = Result<Vec<SharedItem>, AppError>> + Send;
}

/// The query of a wishlist page, validated
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WishlistQuery {
    /// Another member's wishlist, by their user_uuid written in full
    pub user_uuid: Option<String>,
    pub search: Option<String>,
    pub order: AddedOrder,
    pub page: i64,
    pub limit: i64,
}

/// The wish after an add, and whether the add created it
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AddedWish {
    pub wish: ShownWish,
    pub is_new: bool,
}

pub struct WishlistService<R> {
    repository: R,
}

impl<R: WishlistRepository> WishlistService<R> {
    pub fn new(repository: R) -> Self {
        Self { repository }
    }

    /// The member's own wishlist, or another member's
    pub async fn page(
        &self,
        member_id: i32,
        query: WishlistQuery,
    ) -> Result<Page<WishlistCard>, AppError> {
        let owner_id = match query.user_uuid {
            None => member_id,
            Some(user_uuid) => {
                let owner_id = self
                    .repository
                    .member_by_uuid(&user_uuid)
                    .await?
                    .ok_or_else(|| AppError::ResourceNotFoundByKey {
                        resource: "User",
                        key: user_uuid.clone(),
                    })?;
                if owner_id != member_id
                    && !self
                        .repository
                        .shows_wishlist_to(owner_id, member_id)
                        .await?
                {
                    return Err(AppError::WishlistForbidden { user_uuid });
                }
                owner_id
            }
        };
        // A blank search searches nothing
        let search = query
            .search
            .as_deref()
            .map(python_strip)
            .filter(|search| !search.is_empty());
        let offset = offset(query.page, query.limit)?;
        let items = self
            .repository
            .cards(owner_id, search, query.order, query.limit, offset)
            .await?;
        let total = self.repository.count_cards(owner_id, search).await?;
        Ok(Page {
            items,
            total,
            page: query.page,
            limit: query.limit,
            total_pages: (total + query.limit - 1) / query.limit,
        })
    }

    /// The same rule as the page: a wish of another member is seen while they have a public
    /// collection and no block stands between them and the viewer
    pub async fn wish(&self, member_id: i32, wish_id: i32) -> Result<ShownWish, AppError> {
        let not_found = || AppError::ResourceNotFound {
            resource: "Wishlist item",
            id: i64::from(wish_id),
        };
        let owner_id = self
            .repository
            .owner_of(wish_id)
            .await?
            .ok_or_else(not_found)?;
        if owner_id != member_id
            && !self
                .repository
                .shows_wishlist_to(owner_id, member_id)
                .await?
        {
            return Err(AppError::WishForbidden { wish_id });
        }
        let wish = self.repository.wish(wish_id).await?.ok_or_else(not_found)?;
        shown(wish)
    }

    /// Adding a wish the member already has changes nothing
    pub async fn add(
        &self,
        member_id: i32,
        reference: &DiscogsReference,
    ) -> Result<AddedWish, AppError> {
        let existing = |wish: Wish| added(wish, reference.kind, false);
        let found = self
            .repository
            .wish_for(member_id, &reference.external_id, reference.kind)
            .await?;
        if let Some(wish) = found {
            return existing(wish);
        }
        if let Some(wish) = self.repository.add(member_id, reference).await? {
            return added(wish, reference.kind, true);
        }
        let raced = self
            .repository
            .wish_for(member_id, &reference.external_id, reference.kind)
            .await?;
        raced.map_or_else(
            || {
                Err(AppError::unexpected(std::io::Error::other(
                    "the wish refused as a duplicate is not found",
                )))
            },
            existing,
        )
    }

    pub async fn remove(&self, member_id: i32, wish_id: i32) -> Result<(), AppError> {
        if self.repository.remove(member_id, wish_id).await? {
            Ok(())
        } else {
            Err(AppError::ResourceNotFound {
                resource: "Wishlist item",
                id: i64::from(wish_id),
            })
        }
    }
}

/// The answer to an add names the kind and the source of the request, whatever the row says
fn added(wish: Wish, kind: EntityKind, is_new: bool) -> Result<AddedWish, AppError> {
    let wish = Wish {
        entity_type: kind.name().to_owned(),
        source: SOURCE.to_owned(),
        ..wish
    };
    Ok(AddedWish {
        wish: shown(wish)?,
        is_new,
    })
}

/// WishlistItemResponse requires a title and a cover: Python fails on the response, a bare 500
fn shown(wish: Wish) -> Result<ShownWish, AppError> {
    let id = wish.id;
    wish.shown().ok_or_else(|| {
        AppError::unexpected(std::io::Error::other(format!(
            "response validation failed: wish {id} has no title or no cover"
        )))
    })
}
