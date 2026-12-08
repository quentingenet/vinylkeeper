//! The one place where an error becomes an HTTP response. Every error body is
//! `{"code": int, "message": str, "details": object}`, as in app/core/handlers.py. The web app and
//! the mobile apps read `code` and `message` (vinylkeeper_front/src/utils/apiError.ts).

use std::panic::Location;

use axum::Json;
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use serde::Serialize;
use serde_json::{Map, Value};
use vinylkeeper_application::error::AppError;
use vinylkeeper_domain::spinning::FilterRefusal;
use vinylkeeper_domain::text::{python_isoformat, python_repr};

/// Code of the errors raised by the routing, before any endpoint (Starlette's HTTPException)
pub const ROUTING_ERROR_CODE: u16 = 9998;
/// app/core/exceptions.py ErrorCode.INVALID_CREDENTIALS
pub const INVALID_CREDENTIALS_CODE: u16 = 1000;
/// app/core/exceptions.py ErrorCode.ACCOUNT_LOCKED
pub const ACCOUNT_LOCKED_CODE: u16 = 1003;
/// app/core/exceptions.py ErrorCode.TERMS_NOT_ACCEPTED
pub const TERMS_NOT_ACCEPTED_CODE: u16 = 1008;
/// app/core/exceptions.py ErrorCode.REFRESH_TOKEN_NOT_FOUND
pub const REFRESH_TOKEN_NOT_FOUND_CODE: u16 = 1009;
/// app/core/exceptions.py ErrorCode.INVALID_TOKEN, raised by UnauthorizedError
pub const INVALID_TOKEN_CODE: u16 = 1004;
/// app/core/exceptions.py ErrorCode.CSRF_TOKEN_INVALID, raised by CsrfValidationError
pub const CSRF_TOKEN_INVALID_CODE: u16 = 4004;
/// app/core/exceptions.py ErrorCode.INVALID_INPUT
pub const VALIDATION_ERROR_CODE: u16 = 3000;
/// app/core/exceptions.py ErrorCode.SERVER_ERROR
pub const SERVER_ERROR_CODE: u16 = 5000;
/// app/core/exceptions.py ErrorCode.RESOURCE_NOT_FOUND
pub const RESOURCE_NOT_FOUND_CODE: u16 = 2000;
/// app/core/exceptions.py ErrorCode.INVALID_REQUEST
pub const INVALID_REQUEST_CODE: u16 = 4000;
/// app/core/exceptions.py ErrorCode.FORBIDDEN
pub const FORBIDDEN_CODE: u16 = 4030;
/// app/core/exceptions.py ErrorCode.FORBIDDEN_OWNER
pub const FORBIDDEN_OWNER_CODE: u16 = 4003;
/// app/core/exceptions.py ErrorCode.RESOURCE_ALREADY_EXISTS, raised by DuplicateFieldError
pub const RESOURCE_ALREADY_EXISTS_CODE: u16 = 2001;
/// app/core/exceptions.py ErrorCode.INVALID_RESOURCE_STATE
pub const INVALID_RESOURCE_STATE_CODE: u16 = 2002;
/// app/core/exceptions.py ErrorCode.QUOTA_EXCEEDED
pub const QUOTA_EXCEEDED_CODE: u16 = 4290;
/// app/core/exceptions.py ErrorCode.USER_NOT_FOUND
pub const USER_NOT_FOUND_CODE: u16 = 1005;
/// app/core/exceptions.py ErrorCode.PASSWORD_UPDATE_FAILED
pub const PASSWORD_UPDATE_FAILED_CODE: u16 = 1007;
/// app/core/exceptions.py ErrorCode.EXTERNAL_SERVICE_ERROR
pub const EXTERNAL_SERVICE_ERROR_CODE: u16 = 5002;

#[derive(Debug, Clone, PartialEq)]
pub struct ApiError {
    pub status: StatusCode,
    pub code: u16,
    pub message: String,
    /// Boxed: most errors have none, and a large error makes every Result larger
    pub details: Box<Map<String, Value>>,
    kind: ErrorKind,
    /// Where the error was raised, for the `File:` of its log line
    location: &'static Location<'static>,
}

/// The handler of app/core/handlers.py the error would go through, which decides its log line
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ErrorKind {
    /// An AppException. Some are raised with `should_log=False`.
    App { logged: bool },
    /// A RequestValidationError (422), with the error list Python logs when it is known:
    /// `[{'type': 'value_error', 'loc': ('body', 'email'), 'msg': '...'}]`
    Validation { errors: Option<String> },
    /// Starlette's HTTPException: no route, or not with this method
    Routing,
    /// Any other exception, a database error included. The cause goes to the logs only.
    Unhandled { cause: String },
}

/// What the log line of an error response needs, left on the response for the layer that knows
/// who made the request (crate::logging::log_errors)
#[derive(Debug, Clone)]
pub struct ErrorReport {
    pub kind: ErrorKind,
    pub status: StatusCode,
    pub code: u16,
    pub message: String,
    pub details: Map<String, Value>,
    pub location: &'static Location<'static>,
}

/// Marks the response of an unexpected error. In Starlette the handler of unhandled exceptions
/// sits outside the CORS middleware, so the CORS layer leaves these responses alone.
#[derive(Debug, Clone, Copy)]
pub struct Unhandled;

/// Fields are serialized in this order, as in the Python responses
#[derive(Serialize)]
struct ErrorBody<'a> {
    code: u16,
    message: &'a str,
    details: &'a Map<String, Value>,
}

impl ApiError {
    #[track_caller]
    pub fn new(status: StatusCode, code: u16, message: impl Into<String>) -> Self {
        Self {
            status,
            code,
            message: message.into(),
            details: Box::default(),
            kind: ErrorKind::App { logged: true },
            location: Location::caller(),
        }
    }

    /// An AppException raised with `should_log=False`
    pub fn unlogged(self) -> Self {
        Self {
            kind: ErrorKind::App { logged: false },
            ..self
        }
    }

    /// DuplicateFieldError: `{"field": "Email", "value": "..."}`
    #[track_caller]
    fn duplicate(field: &str, value: String) -> Self {
        let mut error = Self::new(
            StatusCode::BAD_REQUEST,
            RESOURCE_ALREADY_EXISTS_CODE,
            format!("{field} already exists: {value}"),
        );
        error.details.insert("field".to_owned(), Value::from(field));
        error.details.insert("value".to_owned(), Value::from(value));
        error
    }

    /// A ValidationError of app/core/exceptions.py that names the field to fix
    #[track_caller]
    fn about_field(code: u16, message: String, field: &str) -> Self {
        let mut error = Self::new(StatusCode::BAD_REQUEST, code, message);
        error.details.insert("field".to_owned(), Value::from(field));
        error
    }

    /// An HTTPException raised by Starlette itself
    #[track_caller]
    pub fn routing(status: StatusCode, message: &str) -> Self {
        Self {
            kind: ErrorKind::Routing,
            ..Self::new(status, ROUTING_ERROR_CODE, message)
        }
    }

    /// No route has this path
    #[track_caller]
    pub fn not_found_route() -> Self {
        Self::routing(StatusCode::NOT_FOUND, "Not Found")
    }

    /// The path exists but not with this method
    #[track_caller]
    pub fn method_not_allowed() -> Self {
        Self::routing(StatusCode::METHOD_NOT_ALLOWED, "Method Not Allowed")
    }

    /// Status, code and message are those of FastAPI. The details differ from Pydantic's and the
    /// clients do not read them (decision Q1).
    #[track_caller]
    pub fn validation() -> Self {
        Self {
            kind: ErrorKind::Validation { errors: None },
            ..Self::new(
                StatusCode::UNPROCESSABLE_ENTITY,
                VALIDATION_ERROR_CODE,
                "Validation error",
            )
        }
    }

    /// A 422 from a Pydantic field validator that raised a ValueError: its message is logged
    #[track_caller]
    pub fn value_error(location: &[&str], message: &str) -> Self {
        let location: Vec<String> = location.iter().map(|part| python_repr(part)).collect();
        let errors = format!(
            "[{{'type': 'value_error', 'loc': ({}), 'msg': {}}}]",
            location.join(", "),
            python_repr(&format!("Value error, {message}"))
        );
        Self {
            kind: ErrorKind::Validation {
                errors: Some(errors),
            },
            ..Self::validation()
        }
    }

    /// The cause goes to the logs, never to the client
    #[track_caller]
    pub fn unhandled(cause: impl std::fmt::Display) -> Self {
        Self {
            kind: ErrorKind::Unhandled {
                cause: cause.to_string(),
            },
            ..Self::new(
                StatusCode::INTERNAL_SERVER_ERROR,
                SERVER_ERROR_CODE,
                "An unexpected error occurred",
            )
        }
    }
}

impl From<AppError> for ApiError {
    #[track_caller]
    fn from(error: AppError) -> Self {
        match error {
            AppError::Unauthorized(message) => {
                Self::new(StatusCode::UNAUTHORIZED, INVALID_TOKEN_CODE, message)
            }
            AppError::InvalidCredentials => Self::new(
                StatusCode::UNAUTHORIZED,
                INVALID_CREDENTIALS_CODE,
                error.to_string(),
            ),
            AppError::AccountDisabled => Self::new(
                StatusCode::UNAUTHORIZED,
                ACCOUNT_LOCKED_CODE,
                error.to_string(),
            ),
            AppError::TermsNotAccepted => Self::new(
                StatusCode::UNAUTHORIZED,
                TERMS_NOT_ACCEPTED_CODE,
                error.to_string(),
            ),
            AppError::DuplicateEmail(email) => Self::duplicate("Email", email),
            AppError::DuplicateUsername(username) => Self::duplicate("Username", username),
            AppError::InvalidEmailToken => Self::new(
                StatusCode::BAD_REQUEST,
                INVALID_TOKEN_CODE,
                error.to_string(),
            ),
            AppError::MailNotSent => Self::new(
                StatusCode::INTERNAL_SERVER_ERROR,
                EXTERNAL_SERVICE_ERROR_CODE,
                error.to_string(),
            ),
            AppError::DefaultRoleMissing => Self::new(
                StatusCode::INTERNAL_SERVER_ERROR,
                SERVER_ERROR_CODE,
                error.to_string(),
            ),
            AppError::InvalidResetToken => Self::new(
                StatusCode::BAD_REQUEST,
                INVALID_TOKEN_CODE,
                error.to_string(),
            ),
            AppError::UserNotFound => Self::new(
                StatusCode::UNAUTHORIZED,
                USER_NOT_FOUND_CODE,
                error.to_string(),
            ),
            AppError::PasswordUpdateFailed => Self::new(
                StatusCode::INTERNAL_SERVER_ERROR,
                PASSWORD_UPDATE_FAILED_CODE,
                error.to_string(),
            ),
            AppError::WrongCurrentPassword => Self::about_field(
                INVALID_CREDENTIALS_CODE,
                error.to_string(),
                "current_password",
            ),
            AppError::SameEmail => {
                Self::about_field(VALIDATION_ERROR_CODE, error.to_string(), "new_email")
            }
            AppError::ContactNotSent => Self::new(
                StatusCode::INTERNAL_SERVER_ERROR,
                EXTERNAL_SERVICE_ERROR_CODE,
                error.to_string(),
            ),
            AppError::ResourceNotFound { resource, id } => {
                let mut error = Self::new(
                    StatusCode::NOT_FOUND,
                    RESOURCE_NOT_FOUND_CODE,
                    error.to_string(),
                );
                error
                    .details
                    .insert("resource_type".to_owned(), Value::from(resource));
                error
                    .details
                    .insert("resource_id".to_owned(), Value::from(id));
                error
            }
            AppError::InvalidRequest(message) => {
                Self::new(StatusCode::BAD_REQUEST, INVALID_REQUEST_CODE, message)
            }
            AppError::InvalidRequestField {
                message,
                field,
                value,
            } => {
                let mut error = Self::about_field(INVALID_REQUEST_CODE, message.to_owned(), field);
                error.details.insert("value".to_owned(), Value::from(value));
                error
            }
            AppError::Forbidden(message) => {
                Self::new(StatusCode::FORBIDDEN, FORBIDDEN_CODE, message)
            }
            AppError::NotCollectionOwner { collection_id } => {
                let mut error = Self::new(StatusCode::FORBIDDEN, FORBIDDEN_CODE, error.to_string());
                error
                    .details
                    .insert("collection_id".to_owned(), Value::from(collection_id));
                error
            }
            AppError::Duplicate { field, value } => Self::duplicate(field, value),
            AppError::LastCopy { album_id, copy_id } => {
                let mut error = Self::new(
                    StatusCode::BAD_REQUEST,
                    INVALID_RESOURCE_STATE_CODE,
                    error.to_string(),
                );
                error
                    .details
                    .insert("album_id".to_owned(), Value::from(album_id));
                error
                    .details
                    .insert("copy_id".to_owned(), Value::from(copy_id));
                error
            }
            AppError::AlreadyASave { collection_id } => {
                let mut error = Self::new(
                    StatusCode::BAD_REQUEST,
                    INVALID_RESOURCE_STATE_CODE,
                    error.to_string(),
                );
                error
                    .details
                    .insert("collection_id".to_owned(), Value::from(collection_id));
                error
            }
            AppError::AlreadySaved {
                collection_id,
                save_id,
                ref save_name,
            } => {
                let mut error = Self::new(
                    StatusCode::BAD_REQUEST,
                    INVALID_RESOURCE_STATE_CODE,
                    error.to_string(),
                );
                error
                    .details
                    .insert("collection_id".to_owned(), Value::from(collection_id));
                error
                    .details
                    .insert("save_collection_id".to_owned(), Value::from(save_id));
                error
                    .details
                    .insert("save_name".to_owned(), Value::from(save_name.as_str()));
                error
            }
            AppError::ResourceNotFoundByKey { resource, key } => {
                let mut error = Self::new(
                    StatusCode::NOT_FOUND,
                    RESOURCE_NOT_FOUND_CODE,
                    format!("{resource} with id {key} not found"),
                );
                error
                    .details
                    .insert("resource_type".to_owned(), Value::from(resource));
                error
                    .details
                    .insert("resource_id".to_owned(), Value::from(key));
                error
            }
            AppError::PrivateCollection => Self::new(
                StatusCode::FORBIDDEN,
                FORBIDDEN_OWNER_CODE,
                error.to_string(),
            )
            .unlogged(),
            AppError::ImportTargetNotOwned { collection_id } => {
                let mut error = Self::new(
                    StatusCode::BAD_REQUEST,
                    FORBIDDEN_OWNER_CODE,
                    error.to_string(),
                );
                error
                    .details
                    .insert("collection_id".to_owned(), Value::from(collection_id));
                error
            }
            AppError::CollectionForbidden {
                message,
                collection_id,
            } => {
                let mut error = Self::new(StatusCode::FORBIDDEN, FORBIDDEN_OWNER_CODE, message);
                error
                    .details
                    .insert("collection_id".to_owned(), Value::from(collection_id));
                error
            }
            AppError::WishlistForbidden { ref user_uuid } => {
                let mut error = Self::new(
                    StatusCode::FORBIDDEN,
                    FORBIDDEN_OWNER_CODE,
                    error.to_string(),
                );
                error
                    .details
                    .insert("user_uuid".to_owned(), Value::from(user_uuid.as_str()));
                error
            }
            AppError::WishForbidden { wish_id } => {
                let mut error = Self::new(
                    StatusCode::FORBIDDEN,
                    FORBIDDEN_OWNER_CODE,
                    error.to_string(),
                );
                error
                    .details
                    .insert("wishlist_id".to_owned(), Value::from(wish_id));
                error
            }
            AppError::PendingStatusMissing => Self::new(
                StatusCode::INTERNAL_SERVER_ERROR,
                SERVER_ERROR_CODE,
                error.to_string(),
            ),
            AppError::AlreadyReported(message) => Self::new(
                StatusCode::BAD_REQUEST,
                RESOURCE_ALREADY_EXISTS_CODE,
                message,
            ),
            AppError::QuotaExceeded(message) => {
                Self::new(StatusCode::TOO_MANY_REQUESTS, QUOTA_EXCEEDED_CODE, message).unlogged()
            }
            AppError::InvalidState(message) => Self::new(
                StatusCode::BAD_REQUEST,
                INVALID_RESOURCE_STATE_CODE,
                message,
            ),
            AppError::InvalidInput(message) => {
                Self::new(StatusCode::BAD_REQUEST, VALIDATION_ERROR_CODE, message)
            }
            AppError::InvalidInputDetails { message, details } => {
                let mut error = Self::new(StatusCode::BAD_REQUEST, VALIDATION_ERROR_CODE, message);
                error.details.extend(details);
                error
            }
            AppError::ExternalService { message, details } => {
                let mut error = Self::new(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    EXTERNAL_SERVICE_ERROR_CODE,
                    message,
                );
                error.details.extend(details);
                error
            }
            AppError::RefreshQuotaExceeded { next_refresh_at } => {
                let mut error = Self::new(
                    StatusCode::TOO_MANY_REQUESTS,
                    QUOTA_EXCEEDED_CODE,
                    error.to_string(),
                );
                error.details.insert(
                    "next_refresh_at".to_owned(),
                    Value::from(python_isoformat(&next_refresh_at)),
                );
                error.unlogged()
            }
            AppError::InvalidFilters(refusal) => {
                let mut error = Self::new(
                    StatusCode::BAD_REQUEST,
                    VALIDATION_ERROR_CODE,
                    refusal.to_string(),
                );
                let detail = match refusal {
                    FilterRefusal::TooMany { filter, count } => Some((filter, Value::from(count))),
                    FilterRefusal::UnknownMoods(moods) => Some(("moods", Value::from(moods))),
                    FilterRefusal::BadDecades(decades) => Some(("eras", Value::from(decades))),
                    FilterRefusal::LongGenre => None,
                    FilterRefusal::BadCollections(ids) => Some(("collections", Value::from(ids))),
                    FilterRefusal::BadLimit(limit) => Some(("limit", Value::from(limit))),
                };
                if let Some((key, value)) = detail {
                    error.details.insert(key.to_owned(), value);
                }
                error
            }
            AppError::DiscogsNotConnected => {
                let mut error = Self::new(
                    StatusCode::BAD_REQUEST,
                    INVALID_RESOURCE_STATE_CODE,
                    error.to_string(),
                );
                error
                    .details
                    .insert("reason".to_owned(), Value::from("not_connected"));
                error.unlogged()
            }
            AppError::DiscogsNotCompleted { reason } => {
                let mut error = Self::new(
                    StatusCode::BAD_REQUEST,
                    VALIDATION_ERROR_CODE,
                    error.to_string(),
                );
                error
                    .details
                    .insert("reason".to_owned(), Value::from(reason));
                error.unlogged()
            }
            AppError::ImageProcessingFailed => Self::new(
                StatusCode::INTERNAL_SERVER_ERROR,
                SERVER_ERROR_CODE,
                error.to_string(),
            ),
            AppError::Unexpected(source) => Self::unhandled(source),
        }
    }
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        let body = ErrorBody {
            code: self.code,
            message: &self.message,
            details: &self.details,
        };
        let mut response = (self.status, Json(body)).into_response();
        if matches!(self.kind, ErrorKind::Unhandled { .. }) {
            response.extensions_mut().insert(Unhandled);
        }
        response.extensions_mut().insert(ErrorReport {
            kind: self.kind,
            status: self.status,
            code: self.code,
            message: self.message,
            details: *self.details,
            location: self.location,
        });
        response
    }
}
