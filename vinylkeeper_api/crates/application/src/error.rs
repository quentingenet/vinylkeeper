use thiserror::Error;
use time::OffsetDateTime;

/// The error of every use case. Variants are added with the use cases that raise them, after the
/// codes of app/core/exceptions.py.
#[derive(Debug, Error)]
pub enum AppError {
    /// 401 with code 1004 (UnauthorizedError), the message says why
    #[error("{0}")]
    Unauthorized(&'static str),
    /// 401 with code 1000: unknown email or wrong password, never told apart
    #[error("Invalid email or password")]
    InvalidCredentials,
    /// 401 with code 1003 (AccountLockedError), on login with the right password
    #[error("Account is disabled")]
    AccountDisabled,
    /// 401 with code 1008, on login of an account that never accepted the terms
    #[error("Terms and conditions not accepted")]
    TermsNotAccepted,
    /// 400 with code 2001 (DuplicateEmailError), with the address as normalized
    #[error("Email already exists: {0}")]
    DuplicateEmail(String),
    /// 400 with code 2001 (DuplicateUsernameError)
    #[error("Username already exists: {0}")]
    DuplicateUsername(String),
    /// 400 with code 1004: not a 401, which would make the client refresh its session
    #[error("Invalid or expired confirmation link")]
    InvalidEmailToken,
    /// 500 with code 5002, when the member waits for the mail
    #[error("The confirmation email could not be sent, please try again later")]
    MailNotSent,
    /// 500 with code 5000: the reference data of the database lacks the role "user"
    #[error("Default user role not found")]
    DefaultRoleMissing,
    /// 400 with code 1004 (InvalidResetTokenError)
    #[error("Invalid or expired reset token")]
    InvalidResetToken,
    /// 401 with code 1005 (UserNotFoundError)
    #[error("User not found")]
    UserNotFound,
    /// 500 with code 1007 (PasswordUpdateError)
    #[error("Failed to update password")]
    PasswordUpdateFailed,
    /// 400 with code 1000 and the field: the session itself is valid, so not a 401
    #[error("Wrong current password")]
    WrongCurrentPassword,
    /// 400 with code 3000 and the field new_email
    #[error("This is already your email address")]
    SameEmail,
    /// 500 with code 5002, for the contact form
    #[error("Your message could not be sent, please try again later")]
    ContactNotSent,
    /// 404 with code 2000 (ResourceNotFoundError), "Spot with id 4 not found"
    #[error("{resource} with id {id} not found")]
    ResourceNotFound { resource: &'static str, id: i64 },
    /// 400 with code 2002 (INVALID_RESOURCE_STATE), the album and the copy in the details
    #[error("An album keeps at least one copy: remove the album from the collection instead")]
    LastCopy { album_id: i64, copy_id: i64 },
    /// 400 with code 2002 (INVALID_RESOURCE_STATE), the collection in the details
    #[error("This collection is already a save: it cannot be saved again")]
    AlreadyASave { collection_id: i32 },
    /// 400 with code 2002 (INVALID_RESOURCE_STATE), the collection and its save in the details
    #[error(
        "This collection is already saved as “{save_name}”: delete that save to make a new one"
    )]
    AlreadySaved {
        collection_id: i32,
        save_id: i32,
        save_name: String,
    },
    /// 400 with code 2001 (DuplicateFieldError), "like already exists: collection_5"
    #[error("{field} already exists: {value}")]
    Duplicate { field: &'static str, value: String },
    /// The same 404 for a resource reached by a text key, such as a share token
    #[error("{resource} with id {key} not found")]
    ResourceNotFoundByKey { resource: &'static str, key: String },
    /// 400 with code 4000 (ValidationError with INVALID_REQUEST): the request is well formed but
    /// cannot be applied, the message says why
    #[error("{0}")]
    InvalidRequest(String),
    /// 400 with code 4000 (ValidationError with INVALID_REQUEST), the field and the value sent in
    /// the details
    #[error("{message}")]
    InvalidRequestField {
        message: &'static str,
        field: &'static str,
        value: String,
    },
    /// 403 with code 4030 (ForbiddenError)
    #[error("{0}")]
    Forbidden(&'static str),
    /// 403 with code 4003 (FORBIDDEN_OWNER) and the collection id in the details
    #[error("{message}")]
    CollectionForbidden {
        message: &'static str,
        collection_id: i32,
    },
    /// 400 with code 4003 (ValidationError with FORBIDDEN_OWNER), the collection id in the
    /// details: an import into a collection of someone else
    #[error("Records can only be imported into one of your collections")]
    ImportTargetNotOwned { collection_id: i32 },
    /// 403 with code 4030 (ForbiddenError), the collection id in the details
    #[error("You don't own collection {collection_id}")]
    NotCollectionOwner { collection_id: i32 },
    /// 403 with code 4003 (FORBIDDEN_OWNER), the user_uuid asked in the details
    #[error("You don't have permission to view this wishlist (user has no public collections)")]
    WishlistForbidden { user_uuid: String },
    /// 403 with code 4003 (FORBIDDEN_OWNER), the wishlist id in the details
    #[error(
        "You don't have permission to view this wishlist item (owner has no public collections)"
    )]
    WishForbidden { wish_id: i32 },
    /// 403 with code 4003 (FORBIDDEN_OWNER) and no details: the share link of a private
    /// collection
    #[error("This collection is private")]
    PrivateCollection,
    /// 500 with code 5000 (ServerError): the reference data lacks the status "pending"
    #[error("Pending moderation status not found in database")]
    PendingStatusMissing,
    /// 400 with code 2001 (RESOURCE_ALREADY_EXISTS): the member's report of this target is open,
    /// or less than a day old
    #[error("{0}")]
    AlreadyReported(&'static str),
    /// 429 with code 4290 (QuotaExceededError): the daily quota of reports is used up
    #[error("{0}")]
    QuotaExceeded(&'static str),
    /// 400 with code 2002 (INVALID_RESOURCE_STATE): "This report is already resolved."
    #[error("{0}")]
    InvalidState(String),
    /// 400 with code 3000 (ValidationError with INVALID_INPUT), the message says why
    #[error("{0}")]
    InvalidInput(String),
    /// 400 with code 3000 (ValidationError with INVALID_INPUT), with details
    #[error("{message}")]
    InvalidInputDetails {
        message: String,
        details: serde_json::Map<String, serde_json::Value>,
    },
    /// 500 with code 5002 (ServerError with EXTERNAL_SERVICE_ERROR): Discogs failed
    #[error("{message}")]
    ExternalService {
        message: String,
        details: serde_json::Map<String, serde_json::Value>,
    },
    /// 429 with code 4290 (QuotaExceededError): the member re-evaluated their collections within
    /// the window, the next possible time in the details
    #[error("No re-evaluation left for now: the next one is possible later")]
    RefreshQuotaExceeded { next_refresh_at: OffsetDateTime },
    /// 400 with code 3000 (ValidationError with INVALID_INPUT): filters of Spinning now refused,
    /// the details telling which
    #[error("{0}")]
    InvalidFilters(vinylkeeper_domain::spinning::FilterRefusal),
    /// 400 with code 3000 and the reason in the details, not logged: an expired or refused
    /// Discogs authorization is a normal outcome
    #[error("The Discogs connection could not be completed, please start it again")]
    DiscogsNotCompleted { reason: &'static str },
    /// 400 with code 2002 (INVALID_RESOURCE_STATE), reason not_connected in the details, not
    /// logged: asked again by the dialog right after a disconnection
    #[error("Connect your Discogs account first")]
    DiscogsNotConnected,
    /// 500 with code 5000 (ServerError): a cover fetched could not be decoded or encoded
    #[error("Failed to process image")]
    ImageProcessingFailed,
    /// A failure nobody expects, such as a database error. In the Python backend it reaches the
    /// handler of unhandled exceptions, and the client gets a bare 500.
    #[error(transparent)]
    Unexpected(Box<dyn std::error::Error + Send + Sync>),
}

impl AppError {
    pub fn unexpected(error: impl std::error::Error + Send + Sync + 'static) -> Self {
        Self::Unexpected(Box::new(error))
    }
}
