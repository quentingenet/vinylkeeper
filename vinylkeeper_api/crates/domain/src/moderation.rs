//! Moderation of the spots of the Atlas: each suggestion or edit of a published spot opens a
//! request that an admin approves or rejects.

use time::OffsetDateTime;

use crate::atlas::PlaceType;

/// The spot of a request, with what an admin may correct. Texts are shown as stored, untrimmed.
#[derive(Debug, Clone, PartialEq)]
pub struct ModeratedPlace {
    pub id: i32,
    pub name: String,
    pub city: String,
    pub country: String,
    pub description: Option<String>,
    pub address: String,
    pub source_url: Option<String>,
    pub place_type: PlaceType,
    pub is_moderated: bool,
    pub is_valid: bool,
    pub updated_at: OffsetDateTime,
}

/// The member who asked, shown by user_uuid: the internal id never leaves the API
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Requester {
    pub username: String,
    pub user_uuid: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ModerationStatus {
    pub id: i32,
    pub name: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ModerationRequest {
    pub id: i32,
    pub created_at: OffsetDateTime,
    pub submitted_at: OffsetDateTime,
    pub place: ModeratedPlace,
    pub requester: Requester,
    pub status: ModerationStatus,
}

/// Approved counts only the requests whose spot is still valid: a spot removed later keeps its
/// approved request, for the history
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ModerationStats {
    pub total: i64,
    pub pending: i64,
    pub approved: i64,
    pub rejected: i64,
}

/// What an admin decides, with the name of the status it gives
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Decision {
    /// The spot is published
    Approve,
    /// The spot is unpublished and removed
    Reject,
}

impl Decision {
    pub fn status_name(self) -> &'static str {
        match self {
            Self::Approve => "approved",
            Self::Reject => "rejected",
        }
    }
}
