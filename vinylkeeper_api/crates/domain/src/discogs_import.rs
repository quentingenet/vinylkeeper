//! Rules of the import of a Discogs collection (app/services/discogs_import_service.py): the
//! pages asked, the limits, and the messages shown to the member when an import cannot go on.

use std::fmt;

use crate::text::quote;

/// The largest page Discogs serves
pub const PAGE_SIZE: u32 = 100;
pub const MAX_ITEMS: i64 = 10_000;
/// Half of the 60 requests a minute of a token: the other half stays for the live search
pub const IMPORT_MIN_INTERVAL_MS: u64 = 2000;
pub const WRITE_BATCH_SIZE: usize = 100;
/// An import not updated for that long belongs to a stopped worker: the next run resumes it
pub const STALE_AFTER_SECONDS: i64 = 180;
/// The advisory lock that lets one import run at a time on the whole server
pub const IMPORT_LOCK_KEY: i64 = 7_420_291_001;

pub const NEW_COLLECTION_DESCRIPTION: &str = "Imported from Discogs";

/// The name of the collection created for an import, before a number makes it free
pub fn new_collection_name(discogs_username: &str) -> String {
    format!("Discogs import ({discogs_username})")
}

/// The collection, oldest first: records are added in the order they entered it
pub fn collection_path(username: &str, page: u32, per_page: u32) -> String {
    format!(
        "/users/{}/collection/folders/0/releases?per_page={per_page}&page={page}&sort=added&sort_order=asc",
        quote(username)
    )
}

/// The wantlist, oldest first: the same item format as the collection
pub fn wants_path(username: &str, page: u32, per_page: u32) -> String {
    format!(
        "/users/{}/wants?per_page={per_page}&page={page}&sort=added&sort_order=asc",
        quote(username)
    )
}

/// What is read: the collection or the wantlist
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ImportList {
    Collection,
    Wantlist,
}

impl ImportList {
    pub fn name(self) -> &'static str {
        match self {
            Self::Collection => "collection",
            Self::Wantlist => "wantlist",
        }
    }

    pub fn path(self, username: &str, page: u32, per_page: u32) -> String {
        match self {
            Self::Collection => collection_path(username, page, per_page),
            Self::Wantlist => wants_path(username, page, per_page),
        }
    }

    /// The key of the items in a page
    pub fn items_key(self) -> &'static str {
        match self {
            Self::Collection => "releases",
            Self::Wantlist => "wants",
        }
    }

    /// The refusal of a list Discogs keeps private
    pub fn private(self) -> ImportFailure {
        match self {
            Self::Collection => ImportFailure::PrivateCollection,
            Self::Wantlist => ImportFailure::PrivateWantlist,
        }
    }
}

/// An import that cannot go on (DiscogsImportError), with the message shown to the member
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ImportFailure {
    PrivateCollection,
    PrivateWantlist,
    UserNotFound,
    TooLarge { items: i64, list: ImportList },
    Unavailable,
    CollectionDeleted,
    NotConnected,
}

impl ImportFailure {
    pub fn reason(&self) -> &'static str {
        match self {
            Self::PrivateCollection | Self::PrivateWantlist => "private",
            Self::UserNotFound => "not_found",
            Self::TooLarge { .. } => "too_large",
            Self::Unavailable => "unavailable",
            Self::CollectionDeleted => "collection_deleted",
            Self::NotConnected => "not_connected",
        }
    }
}

impl fmt::Display for ImportFailure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::PrivateCollection => f.write_str(
                "This Discogs collection is private. Make it public in your Discogs privacy settings, then try again.",
            ),
            Self::PrivateWantlist => f.write_str(
                "Your Discogs wantlist is private. Make it public in your Discogs privacy settings, then import again.",
            ),
            Self::UserNotFound => f.write_str("No Discogs user with this name."),
            Self::TooLarge { items, list } => write!(
                f,
                "This {} holds {items} items: imports are limited to {MAX_ITEMS} for now.",
                list.name()
            ),
            Self::Unavailable => {
                f.write_str("Discogs is not answering right now. Try again in a few minutes.")
            }
            Self::CollectionDeleted => f.write_str("The collection of this import was deleted."),
            Self::NotConnected => f.write_str(
                "Your Discogs account is no longer connected. Connect it again, then import.",
            ),
        }
    }
}

/// The message of an import stopped by anything else
pub const UNEXPECTED_FAILURE: &str = "The import stopped on an unexpected error. Try again.";
pub const UNEXPECTED_WANTLIST_FAILURE: &str = "The wantlist stopped on an unexpected error. Import again: records already added are not added twice.";

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paths_quote_the_username() {
        assert_eq!(
            collection_path("a b/c", 2, 100),
            "/users/a%20b%2Fc/collection/folders/0/releases?per_page=100&page=2&sort=added&sort_order=asc"
        );
        assert_eq!(
            wants_path("élise", 1, 1),
            "/users/%C3%A9lise/wants?per_page=1&page=1&sort=added&sort_order=asc"
        );
    }

    #[test]
    fn failures_say_what_python_says() {
        let large = ImportFailure::TooLarge {
            items: 12000,
            list: ImportList::Wantlist,
        };
        assert_eq!(
            large.to_string(),
            "This wantlist holds 12000 items: imports are limited to 10000 for now."
        );
        assert_eq!(large.reason(), "too_large");
        assert_eq!(ImportList::Wantlist.private().reason(), "private");
    }
}
