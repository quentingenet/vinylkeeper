pub mod account;
pub mod atlas;
pub mod auth;
pub mod blocks;
pub mod collection_copies;
pub mod collection_edits;
pub mod collections;
pub mod dashboard;
pub mod discogs_import;
pub mod discogs_usage;
pub mod exports;
pub mod external_references;
pub mod images;
pub mod members;
pub mod moderation;
pub mod reports;
pub mod request_proxy;
pub mod root;
pub mod shared;
pub mod signup;
pub mod spinning_now;
pub mod spots;
pub mod users;
pub mod wishlist;

use serde::Serialize;

/// MessageResponse: a single message, for operations that return nothing else
#[derive(Serialize)]
pub struct MessageResponse {
    message: String,
}

impl MessageResponse {
    pub fn new(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
        }
    }
}
