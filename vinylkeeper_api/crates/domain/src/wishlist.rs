//! What a member wants: albums and artists of Discogs or MusicBrainz, grouped by work on the
//! wishlist page as in the collections.

use time::OffsetDateTime;

/// One wanted pressing of a work, with the pressing details of its album when it is known
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WishedPressing {
    /// The wishlist row, to remove it or move it to a collection
    pub id: i32,
    pub external_id: String,
    /// The album title, cleaned by the enrichment, over the one sent with the wish
    pub title: String,
    pub image_url: Option<String>,
    pub created_at: OffsetDateTime,
    pub release_year: Option<i16>,
    pub country: Option<String>,
    pub label: Option<String>,
    pub catno: Option<String>,
    pub formats: Vec<String>,
}

/// A card of the wishlist page: a work, or an artist. Its id, title, cover and date are those of
/// its first wanted pressing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WishlistCard {
    pub id: i32,
    /// The name in entity_types: album or artist
    pub entity_type: String,
    pub external_id: String,
    pub title: String,
    pub image_url: Option<String>,
    pub created_at: OffsetDateTime,
    pub pressings_count: i64,
    /// Every wanted pressing of an album work, first added first; none for an artist
    pub pressings: Vec<WishedPressing>,
}

/// A wishlist row as stored: the title and the cover may be missing
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Wish {
    pub id: i32,
    pub external_id: String,
    pub title: Option<String>,
    pub image_url: Option<String>,
    pub created_at: OffsetDateTime,
    /// Lowercase names, "unknown" when the row has none
    pub entity_type: String,
    pub source: String,
}

/// A wish as WishlistItemResponse shows it: the title and the cover are required there
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ShownWish {
    pub id: i32,
    pub external_id: String,
    pub title: String,
    pub image_url: String,
    pub created_at: OffsetDateTime,
    pub entity_type: String,
    pub source: String,
}

impl Wish {
    /// None when the response schema would refuse it
    pub fn shown(self) -> Option<ShownWish> {
        Some(ShownWish {
            id: self.id,
            external_id: self.external_id,
            title: self.title?,
            image_url: self.image_url?,
            created_at: self.created_at,
            entity_type: self.entity_type,
            source: self.source,
        })
    }
}
