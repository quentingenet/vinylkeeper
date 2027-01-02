//! Reading collections (the read side of app/services/collection_service.py)

use std::collections::HashMap;
use std::future::Future;
use time::OffsetDateTime;

use vinylkeeper_domain::collections::{CollectionCard, CollectionDetails, Owner, SharedCollection};
use vinylkeeper_domain::records::{CollectionArtist, Pressing, Record};

use crate::error::AppError;
use crate::offset;

/// Covers on the card of a collection
const PREVIEW_IMAGES: i64 = 6;

/// What a write or an export needs to know of a collection
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CollectionHead {
    pub owner_id: i32,
    pub name: String,
    pub created_at: OffsetDateTime,
}

/// A collection of a list page, before its likes, covers and save are read in batch
#[derive(Debug, Clone, PartialEq)]
pub struct ListedCollection {
    pub id: i32,
    pub name: String,
    pub description: Option<String>,
    pub is_public: bool,
    pub share_token: String,
    pub mood_id: Option<i32>,
    pub owner: Owner,
    pub albums_count: i64,
    pub artists_count: i64,
    pub created_at: OffsetDateTime,
    pub updated_at: OffsetDateTime,
    pub saved_from_collection_id: Option<i32>,
}

/// The order of the public collections. Any other value of `sort_by` is the default.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PublicOrder {
    UpdatedAt,
    CreatedAt,
    LikesCount,
}

impl PublicOrder {
    pub fn from_param(sort_by: Option<&str>) -> Self {
        match sort_by {
            Some("created_at") => Self::CreatedAt,
            Some("likes_count") => Self::LikesCount,
            _ => Self::UpdatedAt,
        }
    }
}

/// The order of the records or the artists of a collection, by when they were added or from A to Z.
/// Any other value of `sort_order` is the default.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AddedOrder {
    /// Latest first (for a record: by its last pressing added)
    Newest,
    /// Earliest first (for a record: by its first pressing added)
    Oldest,
    /// By artist, then by album (for a record: as named by its first pressing added)
    Artist,
    /// By album, then by artist. Artists have only their name: the same as `Artist`.
    Title,
}

impl AddedOrder {
    pub fn from_param(sort_order: Option<&str>) -> Self {
        match sort_order {
            Some("oldest") => Self::Oldest,
            Some("artist") => Self::Artist,
            Some("title") => Self::Title,
            _ => Self::Newest,
        }
    }
}

/// What a search looks into
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SearchScope {
    Albums,
    Artists,
    Both,
}

impl SearchScope {
    /// album, artist, albums, artists or both, exactly
    pub fn parse(search_type: &str) -> Option<Self> {
        match search_type {
            "album" | "albums" => Some(Self::Albums),
            "artist" | "artists" => Some(Self::Artists),
            "both" => Some(Self::Both),
            _ => None,
        }
    }

    pub fn albums(self) -> bool {
        matches!(self, Self::Albums | Self::Both)
    }

    pub fn artists(self) -> bool {
        matches!(self, Self::Artists | Self::Both)
    }
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct SearchResults {
    pub albums: Vec<Pressing>,
    pub artists: Vec<CollectionArtist>,
}

/// Whether a collection is shown to a member
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Visibility {
    pub is_public: bool,
    pub owner_id: i32,
    /// The viewer or the owner blocked the other, or the account of the owner is disabled
    pub blocked: bool,
}

/// Likes of a collection, and whether the viewer is among them
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Likes {
    pub count: i64,
    pub liked_by_viewer: bool,
}

pub trait CollectionRepository: Send + Sync {
    /// The collection with its owner, its likes, and whether the viewer likes it
    fn details(
        &self,
        id: i32,
        viewer_id: i32,
    ) -> impl Future<Output = Result<Option<CollectionDetails>, AppError>> + Send;

    /// Whether the collection shows, and whether its owner and the viewer are blocked either way
    fn visibility(
        &self,
        id: i32,
        viewer_id: i32,
    ) -> impl Future<Output = Result<Option<Visibility>, AppError>> + Send;

    /// The keys of one page of works, in the given order, ties by key
    fn work_keys(
        &self,
        collection_id: i32,
        order: AddedOrder,
        limit: i64,
        offset: i64,
    ) -> impl Future<Output = Result<Vec<String>, AppError>> + Send;

    fn count_works(&self, collection_id: i32)
    -> impl Future<Output = Result<i64, AppError>> + Send;

    /// The pressings of these works with their copies, first added first, each with its work key
    fn pressings(
        &self,
        collection_id: i32,
        work_keys: &[String],
    ) -> impl Future<Output = Result<Vec<(String, Pressing)>, AppError>> + Send;

    /// One page of the artists, with the dates they were added
    fn artists(
        &self,
        collection_id: i32,
        order: AddedOrder,
        limit: i64,
        offset: i64,
    ) -> impl Future<Output = Result<Vec<CollectionArtist>, AppError>> + Send;

    fn count_artists(
        &self,
        collection_id: i32,
    ) -> impl Future<Output = Result<i64, AppError>> + Send;

    /// Albums and artists whose title matches the ILIKE pattern, in no particular order. The
    /// artists keep their own dates. A failing query finds nothing, as in the Python backend.
    fn search(
        &self,
        collection_id: i32,
        pattern: &str,
        scope: SearchScope,
    ) -> impl Future<Output = Result<SearchResults, AppError>> + Send;

    /// The member's collections, newest first
    fn member_collections(
        &self,
        owner_id: i32,
        limit: i64,
        offset: i64,
    ) -> impl Future<Output = Result<Vec<ListedCollection>, AppError>> + Send;

    fn count_member_collections(
        &self,
        owner_id: i32,
    ) -> impl Future<Output = Result<i64, AppError>> + Send;

    /// Public collections of the other members that hold at least an album or an artist
    fn public_collections(
        &self,
        viewer_id: i32,
        order: PublicOrder,
        limit: i64,
        offset: i64,
    ) -> impl Future<Output = Result<Vec<ListedCollection>, AppError>> + Send;

    fn count_public_collections(
        &self,
        viewer_id: i32,
    ) -> impl Future<Output = Result<i64, AppError>> + Send;

    /// Collections without likes are left out
    fn likes(
        &self,
        viewer_id: i32,
        collection_ids: &[i32],
    ) -> impl Future<Output = Result<HashMap<i32, Likes>, AppError>> + Send;

    /// Up to `limit` covers of the Discogs image CDN per collection, one per work, in an order
    /// drawn anew each day
    fn preview_images(
        &self,
        collection_ids: &[i32],
        limit: i64,
    ) -> impl Future<Output = Result<HashMap<i32, Vec<String>>, AppError>> + Send;

    /// The collection of a share link, with its owner
    fn shared(
        &self,
        share_token: &str,
    ) -> impl Future<Output = Result<Option<SharedCollection>, AppError>> + Send;

    fn likes_count(&self, collection_id: i32)
    -> impl Future<Output = Result<i64, AppError>> + Send;

    /// False when the member already likes it
    fn add_like(
        &self,
        member_id: i32,
        collection_id: i32,
    ) -> impl Future<Output = Result<bool, AppError>> + Send;

    /// False when the member did not like it
    fn remove_like(
        &self,
        member_id: i32,
        collection_id: i32,
    ) -> impl Future<Output = Result<bool, AppError>> + Send;

    /// Collection id to the id and name of its saved copy, for those that have one
    fn saves_of(
        &self,
        collection_ids: &[i32],
    ) -> impl Future<Output = Result<HashMap<i32, (i32, String)>, AppError>> + Send;
}

/// One page of a list. `total_pages` is 0 when there is nothing.
#[derive(Debug, Clone, PartialEq)]
pub struct Page<T> {
    pub items: Vec<T>,
    pub total: i64,
    pub page: i64,
    pub limit: i64,
    pub total_pages: i64,
}

pub type CardPage = Page<CollectionCard>;

pub struct CollectionService<R> {
    repository: R,
}

impl<R: CollectionRepository> CollectionService<R> {
    pub fn new(repository: R) -> Self {
        Self { repository }
    }

    /// A private collection of another member is refused, admins included
    pub async fn details(
        &self,
        member_id: i32,
        collection_id: i32,
    ) -> Result<CollectionDetails, AppError> {
        let collection = self
            .repository
            .details(collection_id, member_id)
            .await?
            .ok_or(AppError::ResourceNotFound {
                resource: "Collection",
                id: i64::from(collection_id),
            })?;
        if !collection.is_visible_to(member_id) {
            return Err(AppError::CollectionForbidden {
                message: "You don't have permission to view this collection",
                collection_id,
            });
        }
        if collection.owner_id != member_id {
            self.ensure_visible(member_id, collection_id).await?;
        }
        Ok(collection)
    }

    /// One page of works, each with all its pressings and their copies
    pub async fn records(
        &self,
        member_id: i32,
        collection_id: i32,
        order: AddedOrder,
        page: i64,
        limit: i64,
    ) -> Result<Page<Record>, AppError> {
        self.ensure_visible(member_id, collection_id).await?;
        let items = works(
            &self.repository,
            collection_id,
            order,
            limit,
            offset(page, limit)?,
        )
        .await?;
        let total = self.repository.count_works(collection_id).await?;
        for record in &items {
            check_pressings(record.pressings())?;
        }
        Ok(paged(items, total, page, limit))
    }

    pub async fn artists(
        &self,
        member_id: i32,
        collection_id: i32,
        order: AddedOrder,
        page: i64,
        limit: i64,
    ) -> Result<Page<CollectionArtist>, AppError> {
        self.ensure_visible(member_id, collection_id).await?;
        let total = self.repository.count_artists(collection_id).await?;
        let artists = self
            .repository
            .artists(collection_id, order, limit, offset(page, limit)?)
            .await?;
        check_artists(&artists)?;
        Ok(paged(artists, total, page, limit))
    }

    /// The titles containing `query`, case ignored. `%` and `_` in the query are wildcards, as in
    /// the Python backend, which does not escape them.
    pub async fn search(
        &self,
        member_id: i32,
        collection_id: i32,
        query: &str,
        search_type: &str,
    ) -> Result<SearchResults, AppError> {
        self.ensure_visible(member_id, collection_id).await?;
        let scope =
            SearchScope::parse(search_type).ok_or_else(|| AppError::InvalidRequestField {
                message: "Search type must be 'album', 'artist', 'albums', 'artists', or 'both'",
                field: "search_type",
                value: search_type.to_owned(),
            })?;
        let results = self
            .repository
            .search(collection_id, &format!("%{query}%"), scope)
            .await?;
        check_pressings(&results.albums)?;
        check_artists(&results.artists)?;
        Ok(results)
    }

    /// A member likes a collection they can see, their own included. Returns the new count.
    pub async fn like(&self, member_id: i32, collection_id: i32) -> Result<i64, AppError> {
        self.ensure_visible(member_id, collection_id).await?;
        // The unique constraint settles two likes sent at once
        if !self.repository.add_like(member_id, collection_id).await? {
            return Err(AppError::Duplicate {
                field: "like",
                value: format!("collection_{collection_id}"),
            });
        }
        self.repository.likes_count(collection_id).await
    }

    /// Returns the new count
    pub async fn unlike(&self, member_id: i32, collection_id: i32) -> Result<i64, AppError> {
        self.ensure_visible(member_id, collection_id).await?;
        if !self
            .repository
            .remove_like(member_id, collection_id)
            .await?
        {
            return Err(AppError::ResourceNotFoundByKey {
                resource: "Like",
                key: format!("collection_{collection_id}"),
            });
        }
        self.repository.likes_count(collection_id).await
    }

    /// 404 for an unknown collection, 403 for a private one of another member
    async fn ensure_visible(&self, member_id: i32, collection_id: i32) -> Result<(), AppError> {
        let visibility = self
            .repository
            .visibility(collection_id, member_id)
            .await?
            .ok_or(AppError::ResourceNotFound {
                resource: "Collection",
                id: i64::from(collection_id),
            })?;
        // As if it did not exist: the blocked member is not told
        if visibility.blocked {
            return Err(AppError::ResourceNotFound {
                resource: "Collection",
                id: i64::from(collection_id),
            });
        }
        if visibility.is_public || visibility.owner_id == member_id {
            Ok(())
        } else {
            Err(AppError::CollectionForbidden {
                message: "You don't have permission to view this collection",
                collection_id,
            })
        }
    }

    /// The owner sees which of their collections are saved already
    pub async fn member_collections(
        &self,
        member_id: i32,
        page: i64,
        limit: i64,
    ) -> Result<CardPage, AppError> {
        let total = self.repository.count_member_collections(member_id).await?;
        let listed = self
            .repository
            .member_collections(member_id, limit, offset(page, limit)?)
            .await?;
        let items = self.cards(listed, member_id, true).await?;
        Ok(paged(items, total, page, limit))
    }

    pub async fn public_collections(
        &self,
        member_id: i32,
        order: PublicOrder,
        page: i64,
        limit: i64,
    ) -> Result<CardPage, AppError> {
        let total = self.repository.count_public_collections(member_id).await?;
        let listed = self
            .repository
            .public_collections(member_id, order, limit, offset(page, limit)?)
            .await?;
        let items = self.cards(listed, member_id, false).await?;
        Ok(paged(items, total, page, limit))
    }

    /// Likes, covers and saves of a page, each read in one query
    async fn cards(
        &self,
        listed: Vec<ListedCollection>,
        viewer_id: i32,
        with_saves: bool,
    ) -> Result<Vec<CollectionCard>, AppError> {
        if listed.is_empty() {
            return Ok(Vec::new());
        }
        let ids: Vec<i32> = listed.iter().map(|collection| collection.id).collect();
        let likes = self.repository.likes(viewer_id, &ids).await?;
        let mut previews = self.repository.preview_images(&ids, PREVIEW_IMAGES).await?;
        let mut saves = if with_saves {
            self.repository.saves_of(&ids).await?
        } else {
            HashMap::new()
        };
        Ok(listed
            .into_iter()
            .map(|collection| {
                let likes = likes.get(&collection.id).copied().unwrap_or_default();
                CollectionCard {
                    preview_images: previews.remove(&collection.id).unwrap_or_default(),
                    save: saves.remove(&collection.id),
                    id: collection.id,
                    name: collection.name,
                    description: collection.description,
                    is_public: collection.is_public,
                    share_token: collection.share_token,
                    mood_id: collection.mood_id,
                    owner: collection.owner,
                    likes_count: likes.count,
                    is_liked: likes.liked_by_viewer,
                    albums_count: collection.albums_count,
                    artists_count: collection.artists_count,
                    created_at: collection.created_at,
                    updated_at: collection.updated_at,
                    saved_from_collection_id: collection.saved_from_collection_id,
                }
            })
            .collect())
    }
}

/// One page of works of a collection, each with its pressings first added first
pub(crate) async fn works<R: CollectionRepository>(
    repository: &R,
    collection_id: i32,
    order: AddedOrder,
    limit: i64,
    offset: i64,
) -> Result<Vec<Record>, AppError> {
    let keys = repository
        .work_keys(collection_id, order, limit, offset)
        .await?;
    if keys.is_empty() {
        return Ok(Vec::new());
    }
    let mut by_work: HashMap<String, Vec<Pressing>> = HashMap::new();
    for (key, pressing) in repository.pressings(collection_id, &keys).await? {
        by_work.entry(key).or_default().push(pressing);
    }
    // A pressing enriched in between moved to another work: its old key comes back empty and is
    // left out
    Ok(keys
        .into_iter()
        .filter_map(|key| {
            let pressings = by_work.remove(&key)?;
            Record::new(key, pressings)
        })
        .collect())
}

/// The response schema refuses an album whose Discogs id is not numeric: a bare 500 in the
/// Python backend
fn check_pressings(pressings: &[Pressing]) -> Result<(), AppError> {
    match pressings
        .iter()
        .find(|pressing| !pressing.has_numeric_external_id())
    {
        Some(pressing) => Err(refused(format!(
            "album {} has external id {:?}",
            pressing.id, pressing.external_album_id
        ))),
        None => Ok(()),
    }
}

/// The response schema refuses an artist without title
fn check_artists(artists: &[CollectionArtist]) -> Result<(), AppError> {
    match artists.iter().find(|artist| artist.title.is_none()) {
        Some(artist) => Err(refused(format!("artist {} has no title", artist.id))),
        None => Ok(()),
    }
}

fn refused(reason: String) -> AppError {
    AppError::unexpected(std::io::Error::other(format!(
        "response validation failed: {reason}"
    )))
}

/// page_count of app/utils/pagination.py: 0 pages when there is nothing
fn paged<T>(items: Vec<T>, total: i64, page: i64, limit: i64) -> Page<T> {
    Page {
        items,
        total,
        page,
        limit,
        total_pages: (total + limit - 1) / limit,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_unknown_order_is_the_default() {
        assert_eq!(
            PublicOrder::from_param(Some("likes_count")),
            PublicOrder::LikesCount
        );
        assert_eq!(
            PublicOrder::from_param(Some("created_at")),
            PublicOrder::CreatedAt
        );
        for other in [None, Some(""), Some("name"), Some("Likes_count")] {
            assert_eq!(PublicOrder::from_param(other), PublicOrder::UpdatedAt);
        }
    }

    #[test]
    fn an_unknown_sort_order_is_newest() {
        for (param, order) in [
            ("newest", AddedOrder::Newest),
            ("oldest", AddedOrder::Oldest),
            ("artist", AddedOrder::Artist),
            ("title", AddedOrder::Title),
        ] {
            assert_eq!(AddedOrder::from_param(Some(param)), order);
        }
        for other in [None, Some(""), Some("Title"), Some("name")] {
            assert_eq!(AddedOrder::from_param(other), AddedOrder::Newest);
        }
    }

    #[test]
    fn search_types_are_read_exactly() {
        assert_eq!(SearchScope::parse("album"), Some(SearchScope::Albums));
        assert_eq!(SearchScope::parse("artists"), Some(SearchScope::Artists));
        assert_eq!(SearchScope::parse("both"), Some(SearchScope::Both));
        for refused in ["", "Both", "tracks"] {
            assert_eq!(SearchScope::parse(refused), None);
        }
    }

    #[test]
    fn nothing_to_show_is_zero_pages() {
        assert_eq!(paged(Vec::<()>::new(), 0, 1, 10).total_pages, 0);
        assert_eq!(paged(Vec::<()>::new(), 11, 1, 10).total_pages, 2);
    }
}
