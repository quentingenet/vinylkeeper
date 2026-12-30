//! The mails the use cases send, rendered and sent by the infrastructure (app/mails)

use std::future::Future;

use time::OffsetDateTime;
use vinylkeeper_domain::reports::{CollectionReason, PlaceIssue};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mail<'a> {
    Welcome {
        username: &'a str,
        token: &'a str,
    },
    EmailConfirmation {
        username: &'a str,
        token: &'a str,
    },
    NewUserRegistered {
        username: &'a str,
        user_email: &'a str,
    },
    PasswordReset {
        token: &'a str,
    },
    /// Sent to the new address: the change is applied once its link is opened
    EmailChangeConfirmation {
        username: &'a str,
        new_email: &'a str,
        token: &'a str,
    },
    /// Sent to the current address, so that a change asked from a stolen session is noticed
    EmailChangeNotice {
        username: &'a str,
        new_email: &'a str,
    },
    /// The contact form, sent to the admin
    ContactMessage {
        username: &'a str,
        email: &'a str,
        user_id: i32,
        subject: &'a str,
        message: &'a str,
        sent_at: OffsetDateTime,
    },
    /// A spot suggested or edited, waiting for an admin
    NewAtlasSpot {
        place_name: &'a str,
        city: &'a str,
        country: &'a str,
        place_type: &'a str,
        username: &'a str,
        user_email: &'a str,
        description: Option<&'a str>,
    },
    /// A member reported wrong information on a spot
    AtlasSpotReported {
        place_name: &'a str,
        city: &'a str,
        country: &'a str,
        issues: &'a [PlaceIssue],
        username: &'a str,
        user_email: &'a str,
        comment: Option<&'a str>,
    },
    /// To the member who suggested a spot: an admin approved it, it is on the map
    AtlasSpotApproved {
        username: &'a str,
        place_name: &'a str,
        city: &'a str,
        country: &'a str,
    },
    /// A member reported abuse in a public collection
    CollectionReported {
        collection_id: i32,
        collection_name: &'a str,
        owner_username: &'a str,
        reason: CollectionReason,
        username: &'a str,
        user_email: &'a str,
        comment: Option<&'a str>,
    },
}

impl Mail<'_> {
    /// The member a mail is about, for the logs. None for a reset link, which names nobody.
    pub fn about(&self) -> Option<&str> {
        match self {
            Self::Welcome { username, .. }
            | Self::EmailConfirmation { username, .. }
            | Self::NewUserRegistered { username, .. }
            | Self::EmailChangeConfirmation { username, .. }
            | Self::EmailChangeNotice { username, .. }
            | Self::ContactMessage { username, .. }
            | Self::NewAtlasSpot { username, .. }
            | Self::AtlasSpotReported { username, .. }
            | Self::AtlasSpotApproved { username, .. }
            | Self::CollectionReported { username, .. } => Some(username),
            Self::PasswordReset { .. } => None,
        }
    }
}

pub trait Mailer: Send + Sync {
    /// True when sent. A failure is logged here and never raised.
    fn send(&self, to: &str, mail: Mail<'_>) -> impl Future<Output = bool> + Send;
}
