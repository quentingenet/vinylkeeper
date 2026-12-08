//! Login, refresh and logout (app/endpoints/users.py).
//!
//! The browser keeps its tokens in HttpOnly cookies. The mobile apps have no cookie jar to trust:
//! they send `"client": "native"` at login and their refresh token as a Bearer, and get their
//! tokens in the body, with no cookie set.

use axum::Json;
use axum::extract::{Request, State};
use axum::http::{HeaderMap, StatusCode};
use time::OffsetDateTime;

use serde::de::Error as _;
use serde::{Deserialize, Deserializer, Serialize};
use vinylkeeper_application::auth::AccessTokenIssuer;
use vinylkeeper_application::session::Client;
use vinylkeeper_domain::user::Member;

use vinylkeeper_domain::text::mask_email;

use crate::body::JsonBody;
use crate::cookies::{REFRESH_COOKIE, SetCookies};
use crate::error::{ApiError, REFRESH_TOKEN_NOT_FOUND_CODE};
use crate::logging::set_actor;
use crate::routes::MessageResponse;
use crate::session::{bearer_token, check_csrf, cookie, header_text, parse_cookies};
use crate::state::AppState;

/// UserAuthSchema. Unknown keys are ignored, as on any Pydantic model without extra="forbid".
#[derive(Deserialize)]
pub struct LoginRequest {
    #[serde(deserialize_with = "email")]
    email: String,
    #[serde(deserialize_with = "password")]
    password: String,
    #[serde(default = "web", deserialize_with = "client")]
    client: Client,
}

/// The tokens of a native client, left out for the browser (response_model_exclude_none)
#[derive(Serialize)]
pub(crate) struct SessionTokens {
    #[serde(skip_serializing_if = "Option::is_none")]
    access_token: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    refresh_token: Option<String>,
}

#[derive(Serialize)]
pub struct LoginResponse {
    #[serde(flatten)]
    tokens: SessionTokens,
    #[serde(rename = "isLoggedIn")]
    is_logged_in: bool,
}

#[derive(Serialize)]
pub struct TokenRefreshResponse {
    #[serde(flatten)]
    tokens: SessionTokens,
    message: &'static str,
    #[serde(rename = "isLoggedIn")]
    is_logged_in: bool,
}

/// Pydantic counts the characters of max_length, not the bytes
pub(crate) fn at_most<'de, D: Deserializer<'de>>(
    deserializer: D,
    max: usize,
) -> Result<String, D::Error> {
    let text = String::deserialize(deserializer)?;
    if text.chars().count() > max {
        return Err(D::Error::custom(format!("at most {max} characters")));
    }
    Ok(text)
}

fn email<'de, D: Deserializer<'de>>(deserializer: D) -> Result<String, D::Error> {
    at_most(deserializer, 255)
}

fn password<'de, D: Deserializer<'de>>(deserializer: D) -> Result<String, D::Error> {
    at_most(deserializer, 1024)
}

pub(crate) fn client<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Client, D::Error> {
    match String::deserialize(deserializer)?.as_str() {
        "web" => Ok(Client::Web),
        "native" => Ok(Client::Native),
        _ => Err(D::Error::custom("expected web or native")),
    }
}

pub(crate) fn web() -> Client {
    Client::Web
}

/// start_session: cookies for the browser, the tokens in the body for a native client
pub(crate) fn session_tokens(
    state: &AppState,
    member: &Member,
    client: Client,
    refresh_token: String,
) -> Result<(SetCookies, SessionTokens), ApiError> {
    let access_token = state.keys.access_token(member, OffsetDateTime::now_utc())?;
    Ok(match client {
        Client::Web => (
            SetCookies::session(&state.cookies, &access_token, &refresh_token)?,
            SessionTokens {
                access_token: None,
                refresh_token: None,
            },
        ),
        Client::Native => (
            SetCookies::new(),
            SessionTokens {
                access_token: Some(access_token),
                refresh_token: Some(refresh_token),
            },
        ),
    })
}

pub async fn login(
    State(state): State<AppState>,
    JsonBody(request): JsonBody<LoginRequest>,
) -> Result<(SetCookies, Json<LoginResponse>), ApiError> {
    set_actor(mask_email(&request.email));
    let now = OffsetDateTime::now_utc();
    let member = state
        .login
        .login(&request.email, &request.password, now)
        .await?;
    let refresh_token = state.sessions.open(&member, request.client, now).await?;
    let (cookies, tokens) = session_tokens(&state, &member, request.client, refresh_token)?;
    let response = LoginResponse {
        tokens,
        is_logged_in: true,
    };
    Ok((cookies, Json(response)))
}

/// The refresh token from the Bearer header (native app), else from the cookie (browser)
pub(crate) fn refresh_token(headers: &HeaderMap) -> (Option<String>, Option<String>) {
    let bearer = bearer_token(headers);
    let cookies = header_text(headers, &axum::http::header::COOKIE)
        .map(|header| parse_cookies(&header))
        .unwrap_or_default();
    let from_cookie = cookie(&cookies, REFRESH_COOKIE).map(str::to_owned);
    (bearer, from_cookie)
}

/// The response carries the next refresh token. The one just used stays good for a minute.
pub async fn refresh(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<(SetCookies, Json<TokenRefreshResponse>), ApiError> {
    let (bearer, from_cookie) = refresh_token(&headers);
    let client = if bearer.is_some() {
        Client::Native
    } else {
        Client::Web
    };
    let token = bearer.or(from_cookie).ok_or_else(|| {
        ApiError::new(
            StatusCode::UNAUTHORIZED,
            REFRESH_TOKEN_NOT_FOUND_CODE,
            "Refresh token not found",
        )
        .unlogged()
    })?;
    let now = OffsetDateTime::now_utc();
    let claims = state.sessions.verify(&token)?;
    let found = state.sessions.find(&claims).await?;
    if let Some(member) = &found {
        set_actor(&member.username);
    }
    let member = state.sessions.member(found, &claims, now).await?;
    let next = state.sessions.rotate(&member, &claims, now).await?;
    let (cookies, tokens) = session_tokens(&state, &member, client, next)?;
    // A visit too: the member is back without the login form
    state.login.mark_seen(&member, now).await;
    let response = TokenRefreshResponse {
        tokens,
        message: "Tokens refreshed",
        is_logged_in: true,
    };
    Ok((cookies, Json(response)))
}

/// This device's session ends for good, not only its cookies. Logging out always works, even
/// without a valid refresh token.
pub async fn logout(
    State(state): State<AppState>,
    request: Request,
) -> Result<(SetCookies, Json<MessageResponse>), ApiError> {
    let (parts, _) = request.into_parts();
    let (bearer, from_cookie) = refresh_token(&parts.headers);
    // With the cookies of a browser, another site must not end the member's session
    if bearer.is_none() && from_cookie.is_some() {
        let cookies = header_text(&parts.headers, &axum::http::header::COOKIE)
            .map(|header| parse_cookies(&header))
            .unwrap_or_default();
        check_csrf(&parts, &cookies, state.csrf_enforce)?;
    }
    if let Some(token) = bearer.or(from_cookie)
        && let Ok(claims) = state.sessions.verify(&token)
    {
        state
            .sessions
            .revoke(&claims, OffsetDateTime::now_utc())
            .await;
    }
    Ok((
        SetCookies::cleared(&state.cookies)?,
        Json(MessageResponse::new("Logged out successfully")),
    ))
}
