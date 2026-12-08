//! Collections of records. A member sees their own collections and the public ones of others.

use time::OffsetDateTime;

/// A member shown by username and user_uuid: the internal id never leaves the API
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Owner {
    pub username: String,
    pub user_uuid: String,
}

/// A collection without its records, texts as stored
#[derive(Debug, Clone, PartialEq)]
pub struct CollectionDetails {
    pub id: i32,
    pub name: String,
    pub description: Option<String>,
    pub is_public: bool,
    pub share_token: String,
    pub mood_id: Option<i32>,
    pub owner_id: i32,
    pub owner: Owner,
    pub likes_count: i64,
    pub is_liked: bool,
    pub created_at: OffsetDateTime,
    pub updated_at: OffsetDateTime,
}

/// A collection as its card shows it in a list
#[derive(Debug, Clone, PartialEq)]
pub struct CollectionCard {
    pub id: i32,
    pub name: String,
    pub description: Option<String>,
    pub is_public: bool,
    pub share_token: String,
    pub mood_id: Option<i32>,
    pub owner: Owner,
    pub likes_count: i64,
    pub is_liked: bool,
    /// Works, not pressings: the pressings of one Discogs master count once
    pub albums_count: i64,
    pub artists_count: i64,
    pub created_at: OffsetDateTime,
    pub updated_at: OffsetDateTime,
    /// Up to six covers, one per work, drawn anew each day
    pub preview_images: Vec<String>,
    /// Set on a saved copy: the collection it saves
    pub saved_from_collection_id: Option<i32>,
    /// The saved copy of this collection, if any: its id and name
    pub save: Option<(i32, String)>,
}

impl CollectionDetails {
    /// Public, or the viewer's own
    pub fn is_visible_to(&self, member_id: i32) -> bool {
        self.is_public || self.owner_id == member_id
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn collection(is_public: bool) -> CollectionDetails {
        CollectionDetails {
            id: 1,
            name: "Jazz".to_owned(),
            description: None,
            is_public,
            share_token: "c".repeat(32),
            mood_id: None,
            owner_id: 7,
            owner: Owner {
                username: "alice".to_owned(),
                user_uuid: "11111111-1111-4111-8111-111111111111".to_owned(),
            },
            likes_count: 0,
            is_liked: false,
            created_at: OffsetDateTime::UNIX_EPOCH,
            updated_at: OffsetDateTime::UNIX_EPOCH,
        }
    }

    #[test]
    fn a_private_collection_is_seen_by_its_owner_only() {
        assert!(collection(false).is_visible_to(7));
        assert!(!collection(false).is_visible_to(8));
        assert!(collection(true).is_visible_to(8));
    }
}

/// A collection reached by its share link, with what decides whether it is shown
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SharedCollection {
    pub id: i32,
    pub name: String,
    pub description: Option<String>,
    pub is_public: bool,
    pub owner_id: i32,
    pub owner_username: String,
}

/// A record, an artist or a wish of a shared collection: a title and a cover, nothing about the
/// copies of its owner
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SharedItem {
    pub title: Option<String>,
    pub image_url: Option<String>,
}
