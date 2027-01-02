//! Members reporting wrong information on a spot of the Atlas, or abuse in a public collection
//! of another member, for an admin to check. An admin resolves a report once the target is dealt
//! with, or dismisses it when nothing was wrong.

use time::OffsetDateTime;

use crate::moderation::ModeratedPlace;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReportStatus {
    Open,
    Resolved,
    Dismissed,
}

impl ReportStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Open => "open",
            Self::Resolved => "resolved",
            Self::Dismissed => "dismissed",
        }
    }

    /// The exact name, as the CHECK constraint of the tables and the Literal of the API have it
    pub fn parse(name: &str) -> Option<Self> {
        match name {
            "open" => Some(Self::Open),
            "resolved" => Some(Self::Resolved),
            "dismissed" => Some(Self::Dismissed),
            _ => None,
        }
    }
}

/// How many reports there are of one kind
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct ReportCounts {
    pub total: i64,
    pub open: i64,
    pub resolved: i64,
    pub dismissed: i64,
}

/// The counts of every kind of report, for the admin panel
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct ReportStats {
    pub places: ReportCounts,
    pub collections: ReportCounts,
}

/// What a member can say is wrong about a spot
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PlaceIssue {
    Name,
    Description,
    Address,
    Website,
    Type,
    Closed,
}

impl PlaceIssue {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Name => "name",
            Self::Description => "description",
            Self::Address => "address",
            Self::Website => "website",
            Self::Type => "type",
            Self::Closed => "closed",
        }
    }

    pub fn parse(name: &str) -> Option<Self> {
        match name {
            "name" => Some(Self::Name),
            "description" => Some(Self::Description),
            "address" => Some(Self::Address),
            "website" => Some(Self::Website),
            "type" => Some(Self::Type),
            "closed" => Some(Self::Closed),
            _ => None,
        }
    }

    /// The words of the mail to the admin (ISSUE_LABELS)
    pub fn label(self) -> &'static str {
        match self {
            Self::Name => "Name is wrong",
            Self::Description => "Description is wrong or outdated",
            Self::Address => "Address is wrong, or the spot has moved",
            Self::Website => "Website link is dead or outdated",
            Self::Type => "Spot type is wrong",
            Self::Closed => "Permanently closed",
        }
    }
}

/// A report as the admins list it. Issues are shown as stored.
#[derive(Debug, Clone, PartialEq)]
pub struct PlaceReport {
    pub id: i32,
    pub place: ModeratedPlace,
    pub issues: Vec<String>,
    pub comment: Option<String>,
    pub status: ReportStatus,
    /// Username of the member, None once the account is deleted
    pub reporter: Option<String>,
    pub created_at: OffsetDateTime,
    pub resolved_at: Option<OffsetDateTime>,
}

/// Why a member reports a public collection
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CollectionReason {
    Offensive,
    Spam,
    Other,
}

impl CollectionReason {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Offensive => "offensive",
            Self::Spam => "spam",
            Self::Other => "other",
        }
    }

    pub fn parse(name: &str) -> Option<Self> {
        match name {
            "offensive" => Some(Self::Offensive),
            "spam" => Some(Self::Spam),
            "other" => Some(Self::Other),
            _ => None,
        }
    }

    /// The words of the mail to the admin (REASON_LABELS)
    pub fn label(self) -> &'static str {
        match self {
            Self::Offensive => "Offensive or inappropriate content",
            Self::Spam => "Spam or advertising",
            Self::Other => "Something else",
        }
    }
}

/// The reported collection as it is now, texts as stored
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReportedCollection {
    pub id: i32,
    pub name: String,
    pub description: Option<String>,
    pub is_public: bool,
    /// Username of the owner
    pub owner: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct CollectionReport {
    pub id: i32,
    pub collection: ReportedCollection,
    pub reason: CollectionReason,
    pub comment: Option<String>,
    pub status: ReportStatus,
    pub reporter: Option<String>,
    pub created_at: OffsetDateTime,
    pub resolved_at: Option<OffsetDateTime>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_read_back() {
        for status in [
            ReportStatus::Open,
            ReportStatus::Resolved,
            ReportStatus::Dismissed,
        ] {
            assert_eq!(ReportStatus::parse(status.as_str()), Some(status));
        }
        for issue in [
            PlaceIssue::Name,
            PlaceIssue::Description,
            PlaceIssue::Address,
            PlaceIssue::Website,
            PlaceIssue::Type,
            PlaceIssue::Closed,
        ] {
            assert_eq!(PlaceIssue::parse(issue.as_str()), Some(issue));
        }
        for reason in [
            CollectionReason::Offensive,
            CollectionReason::Spam,
            CollectionReason::Other,
        ] {
            assert_eq!(CollectionReason::parse(reason.as_str()), Some(reason));
        }
        assert_eq!(CollectionReason::parse("Spam"), None);
        assert_eq!(ReportStatus::parse("Open"), None);
        assert_eq!(PlaceIssue::parse("price"), None);
    }
}
