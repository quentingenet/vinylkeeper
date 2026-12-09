//! Forgotten password, and what a member changes about their account (forgot_password,
//! check_reset_token, reset_password, change_my_password, request_email_change,
//! delete_my_account and send_contact_message in app/endpoints/users.py)

use axum::Json;
use axum::extract::State;
use axum::http::header::CONTENT_TYPE;
use axum::http::{HeaderMap, HeaderName, StatusCode};
use serde::de::Error as _;
use serde::{Deserialize, Deserializer, Serialize};
use time::OffsetDateTime;
use vinylkeeper_application::session::Client;
use vinylkeeper_application::signup::MailDomains;
use vinylkeeper_domain::email::ValidEmail;

use vinylkeeper_domain::text::mask_email;

use crate::body::{JsonBody, MemberJson};
use crate::cookies::SetCookies;
use crate::error::ApiError;
use crate::json::serialize_datetime;
use crate::logging::set_actor;
use crate::routes::MessageResponse;
use crate::routes::auth::{SessionTokens, at_most, session_tokens};
use crate::routes::signup::{email, new_password};
use crate::session::{CurrentMember, bearer_token};
use crate::state::AppState;

/// ForgotPasswordSchema: the email is only looked up, never checked
#[derive(Deserialize)]
pub struct ForgotPasswordRequest {
    #[serde(deserialize_with = "at_most_255")]
    email: String,
}

/// ResetTokenSchema
#[derive(Deserialize)]
pub struct ResetTokenRequest {
    #[serde(deserialize_with = "at_most_2048")]
    token: String,
}

/// ResetPasswordSchema: no length limit on this token, unlike the check
#[derive(Deserialize)]
pub struct ResetPasswordRequest {
    token: String,
    #[serde(deserialize_with = "new_password")]
    new_password: String,
}

/// PasswordChangeSchema
#[derive(Deserialize)]
pub struct PasswordChangeRequest {
    #[serde(deserialize_with = "at_most_1024")]
    current_password: String,
    #[serde(deserialize_with = "new_password")]
    new_password: String,
}

/// EmailChangeRequest, extra="forbid". The DNS check runs in the handler, as for the sign up.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EmailChangeRequest {
    #[serde(deserialize_with = "email")]
    new_email: ValidEmail,
    #[serde(deserialize_with = "at_most_1024")]
    current_password: String,
}

/// ContactMessageRequest
#[derive(Deserialize)]
pub struct ContactMessageRequest {
    #[serde(deserialize_with = "subject")]
    subject: String,
    #[serde(deserialize_with = "message")]
    message: String,
}

#[derive(Serialize)]
pub struct PasswordChangeResponse {
    #[serde(flatten)]
    tokens: SessionTokens,
    message: &'static str,
}

#[derive(Serialize)]
pub struct ContactMessageResponse {
    message: &'static str,
    #[serde(serialize_with = "serialize_datetime")]
    sent_at: OffsetDateTime,
}

fn at_most_255<'de, D: Deserializer<'de>>(deserializer: D) -> Result<String, D::Error> {
    at_most(deserializer, 255)
}

fn at_most_1024<'de, D: Deserializer<'de>>(deserializer: D) -> Result<String, D::Error> {
    at_most(deserializer, 1024)
}

fn at_most_2048<'de, D: Deserializer<'de>>(deserializer: D) -> Result<String, D::Error> {
    at_most(deserializer, 2048)
}

/// Between 1 and `max` characters
fn not_empty<'de, D: Deserializer<'de>>(deserializer: D, max: usize) -> Result<String, D::Error> {
    let text = at_most(deserializer, max)?;
    if text.is_empty() {
        return Err(D::Error::custom("at least 1 character"));
    }
    Ok(text)
}

fn subject<'de, D: Deserializer<'de>>(deserializer: D) -> Result<String, D::Error> {
    not_empty(deserializer, 200)
}

fn message<'de, D: Deserializer<'de>>(deserializer: D) -> Result<String, D::Error> {
    not_empty(deserializer, 2000)
}

/// The same answer whether the account exists or not. The link leaves after the response.
pub async fn forgot_password(
    State(state): State<AppState>,
    JsonBody(request): JsonBody<ForgotPasswordRequest>,
) -> Result<Json<MessageResponse>, ApiError> {
    set_actor(mask_email(&request.email));
    if let Some(member) = state
        .credentials
        .reset_recipient(&request.email, OffsetDateTime::now_utc())
        .await?
    {
        let credentials = state.credentials.clone();
        tokio::spawn(async move {
            credentials
                .send_reset(&member, OffsetDateTime::now_utc())
                .await
        });
    }
    Ok(Json(MessageResponse::new(
        "If an account exists with this email, a password reset link has been sent",
    )))
}

/// Lets the page say a link is dead before asking for a new password
pub async fn check_reset_token(
    State(state): State<AppState>,
    JsonBody(request): JsonBody<ResetTokenRequest>,
) -> Result<Json<MessageResponse>, ApiError> {
    state.credentials.check_reset_token(&request.token).await?;
    Ok(Json(MessageResponse::new("Reset link is valid")))
}

pub async fn reset_password(
    State(state): State<AppState>,
    JsonBody(request): JsonBody<ResetPasswordRequest>,
) -> Result<Json<MessageResponse>, ApiError> {
    state
        .credentials
        .reset_password(&request.token, &request.new_password)
        .await?;
    Ok(Json(MessageResponse::new("Password reset successfully")))
}

/// The other sessions are revoked. This one gets tokens for the new token_version, in a new
/// session: cookies for the browser, the body for the app (Bearer).
pub async fn change_password(
    State(state): State<AppState>,
    headers: HeaderMap,
    request: MemberJson<PasswordChangeRequest>,
) -> Result<(SetCookies, Json<PasswordChangeResponse>), ApiError> {
    let MemberJson { session, body } = request;
    let member = state
        .credentials
        .change_password(&session.member, &body.current_password, &body.new_password)
        .await?;
    let client = if bearer_token(&headers).is_some() {
        Client::Native
    } else {
        Client::Web
    };
    let refresh_token = state
        .sessions
        .open(&member, client, OffsetDateTime::now_utc())
        .await?;
    let (cookies, tokens) = session_tokens(&state, &member, client, refresh_token)?;
    let response = PasswordChangeResponse {
        tokens,
        message: "Password changed successfully",
    };
    Ok((session.cookie.then(cookies), Json(response)))
}

/// The email changes once the link sent to the new address is opened. The username never
/// changes.
pub async fn request_email_change(
    State(state): State<AppState>,
    request: MemberJson<EmailChangeRequest>,
) -> Result<(SetCookies, Json<MessageResponse>), ApiError> {
    let MemberJson { session, body } = request;
    if let Err(reason) = state.mail_domains.check(&body.new_email).await {
        return Err(ApiError::value_error(
            &["body", "new_email"],
            &format!("Invalid email format: {reason}"),
        ));
    }
    state
        .credentials
        .request_email_change(
            &session.member,
            &body.new_email.address,
            &body.current_password,
            OffsetDateTime::now_utc(),
        )
        .await?;
    Ok((
        session.cookie,
        Json(MessageResponse::new(
            "A confirmation link has been sent to your new email address",
        )),
    ))
}

/// FastAPI keeps the JSON content type on this empty 204
pub async fn delete_account(
    State(state): State<AppState>,
    session: CurrentMember,
) -> Result<(StatusCode, SetCookies, [(HeaderName, &'static str); 1]), ApiError> {
    state.credentials.delete(&session.member).await?;
    let content_type = [(CONTENT_TYPE, "application/json")];
    Ok((StatusCode::NO_CONTENT, session.cookie, content_type))
}

pub async fn contact(
    State(state): State<AppState>,
    request: MemberJson<ContactMessageRequest>,
) -> Result<(SetCookies, Json<ContactMessageResponse>), ApiError> {
    let MemberJson { session, body } = request;
    let sent_at = state
        .credentials
        .contact(
            &session.member,
            &body.subject,
            &body.message,
            OffsetDateTime::now_utc(),
        )
        .await?;
    let response = ContactMessageResponse {
        message: "Contact message sent successfully",
        sent_at,
    };
    Ok((session.cookie, Json(response)))
}
