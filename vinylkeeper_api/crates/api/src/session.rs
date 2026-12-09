//! The member behind a request on the routes open to visitors (get_optional_user and
//! get_current_user in app/utils/auth_utils/auth.py).
//!
//! The token comes from `Authorization: Bearer` (mobile apps) or else from the access_token
//! cookie (browser). Without either the request is a visitor's. A token that is there must be
//! valid, so an expired session gets a 401 and the web app refreshes it. A browser session that
//! has no csrf_token cookie yet gets one with the response.

use axum::extract::FromRequestParts;
use axum::http::header::{AUTHORIZATION, COOKIE};
use axum::http::request::Parts;
use axum::http::{HeaderMap, HeaderName, Method, StatusCode};
use vinylkeeper_application::error::AppError;
use vinylkeeper_domain::text::python_strip;
use vinylkeeper_domain::user::Member;

use crate::cookies::{CSRF_COOKIE, SetCookies, new_csrf_token, set_cookie};
use crate::error::{ApiError, CSRF_TOKEN_INVALID_CODE, INVALID_TOKEN_CODE};
use crate::logging::set_actor;
use crate::state::AppState;

/// The member on a route open to visitors (get_optional_user)
pub struct OptionalMember {
    pub member: Option<Member>,
    pub cookie: SetCookies,
}

/// The member on a route for members only (get_current_user)
pub struct CurrentMember {
    pub member: Member,
    pub cookie: SetCookies,
}

/// An admin, on the /api/vk-admin routes (require_admin): the session is checked first, so a
/// member gets a 403 even with a bad query or id
pub struct AdminMember {
    pub member: Member,
    pub cookie: SetCookies,
}

/// Methods that change nothing, so a forged cross-site request can do no harm
const SAFE_METHODS: [Method; 3] = [Method::GET, Method::HEAD, Method::OPTIONS];

impl FromRequestParts<AppState> for OptionalMember {
    type Rejection = ApiError;

    async fn from_request_parts(parts: &mut Parts, state: &AppState) -> Result<Self, ApiError> {
        Ok(match session(parts, state).await? {
            Some(CurrentMember { member, cookie }) => Self {
                member: Some(member),
                cookie,
            },
            None => Self {
                member: None,
                cookie: SetCookies::new(),
            },
        })
    }
}

impl FromRequestParts<AppState> for CurrentMember {
    type Rejection = ApiError;

    async fn from_request_parts(parts: &mut Parts, state: &AppState) -> Result<Self, ApiError> {
        session(parts, state).await?.ok_or_else(|| {
            ApiError::new(
                StatusCode::UNAUTHORIZED,
                INVALID_TOKEN_CODE,
                "No access token provided",
            )
            // Expected for every visitor who is not signed in, so it stays out of the log.
            .unlogged()
        })
    }
}

/// None without any token. The checks run in the order of get_current_user: the token, then the
/// CSRF token of a browser session, then the member.
async fn session(parts: &Parts, state: &AppState) -> Result<Option<CurrentMember>, ApiError> {
    let bearer = bearer_token(&parts.headers);
    let cookies = header_text(&parts.headers, &COOKIE)
        .map(|header| parse_cookies(&header))
        .unwrap_or_default();
    let Some(token) = bearer.as_deref().or(cookie(&cookies, "access_token")) else {
        return Ok(None);
    };

    let claims = state.auth.verify(token)?;
    let mut csrf_cookie = None;
    // A token in a header cannot come from another site. Only the cookie needs the CSRF check.
    if bearer.is_none() {
        check_csrf(parts, &cookies, state.csrf_enforce)?;
        if cookie(&cookies, CSRF_COOKIE).is_none() {
            csrf_cookie = Some(set_cookie(
                &state.cookies,
                CSRF_COOKIE,
                &new_csrf_token()?,
                state.cookies.refresh_max_age,
                false,
            )?);
        }
    }
    let found = state.auth.find(&claims).await?;
    if let Some(member) = &found {
        set_actor(&member.username);
    }
    let member = state.auth.check(found, &claims)?;
    Ok(Some(CurrentMember {
        member,
        cookie: SetCookies::from(csrf_cookie),
    }))
}

/// The double-submit check of verify_csrf: on a method that writes, the X-CSRF-Token header must
/// repeat the csrf_token cookie
pub(crate) fn check_csrf(
    parts: &Parts,
    cookies: &[(String, String)],
    enforce: bool,
) -> Result<(), ApiError> {
    if SAFE_METHODS.contains(&parts.method) {
        return Ok(());
    }
    let header = header_text(&parts.headers, &HeaderName::from_static("x-csrf-token"));
    let valid = match (cookie(cookies, CSRF_COOKIE), header.as_deref()) {
        (Some(expected), Some(sent)) => {
            !sent.is_empty() && constant_time_eq(sent.as_bytes(), expected.as_bytes())
        }
        _ => false,
    };
    if valid {
        return Ok(());
    }
    if enforce {
        return Err(ApiError::new(
            StatusCode::FORBIDDEN,
            CSRF_TOKEN_INVALID_CODE,
            "Invalid or missing CSRF token",
        ));
    }
    tracing::warn!(
        path = parts.uri.path(),
        method = parts.method.as_str(),
        "CSRF token missing or mismatched (dry-run)"
    );
    Ok(())
}

/// Like secrets.compare_digest, the time taken does not depend on where the bytes differ. Only a
/// difference of length returns early.
fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let difference = a.iter().zip(b).fold(0u8, |acc, (x, y)| acc | (x ^ y));
    std::hint::black_box(difference) == 0
}

/// The first value of a header, read as Starlette reads it (latin-1)
pub(crate) fn header_text(headers: &HeaderMap, name: &HeaderName) -> Option<String> {
    headers
        .get(name)
        .map(|value| value.as_bytes().iter().map(|&b| char::from(b)).collect())
}

/// "Bearer <token>", the scheme in any case. Another scheme is not a token of the app.
pub(crate) fn bearer_token(headers: &HeaderMap) -> Option<String> {
    let header = header_text(headers, &AUTHORIZATION)?;
    let (scheme, token) = header.split_once(' ').unwrap_or((&header, ""));
    let token = python_strip(token);
    (scheme.eq_ignore_ascii_case("bearer") && !token.is_empty()).then(|| token.to_owned())
}

/// A cookie that is there and not empty, as Python's truth test sees it
pub(crate) fn cookie<'a>(cookies: &'a [(String, String)], name: &str) -> Option<&'a str> {
    cookies
        .iter()
        .rev()
        .find(|(key, _)| key == name)
        .map(|(_, value)| value.as_str())
        .filter(|value| !value.is_empty())
}

/// Starlette's cookie_parser: chunks split on `;`, a chunk without `=` has an empty name, names
/// and values trimmed, quoted values unquoted. A repeated name keeps its last value.
pub(crate) fn parse_cookies(header: &str) -> Vec<(String, String)> {
    header
        .split(';')
        .filter_map(|chunk| {
            let (key, value) = chunk.split_once('=').unwrap_or(("", chunk));
            let (key, value) = (python_strip(key), python_strip(value));
            (!key.is_empty() || !value.is_empty()).then(|| (key.to_owned(), unquote(value)))
        })
        .collect()
}

/// http.cookies._unquote: a value in double quotes loses them, and its backslash escapes
/// (`\"`, `\\`, octal `\073`) are decoded
fn unquote(value: &str) -> String {
    let Some(inner) = value
        .strip_prefix('"')
        .and_then(|rest| rest.strip_suffix('"'))
    else {
        return value.to_owned();
    };
    let mut result = String::with_capacity(inner.len());
    let mut chars = inner.chars();
    while let Some(c) = chars.next() {
        if c != '\\' {
            result.push(c);
            continue;
        }
        if let Some(decoded) = octal_escape(chars.as_str()) {
            result.push(decoded);
            chars.nth(2);
        } else if let Some(escaped) = chars.next() {
            result.push(escaped);
        }
    }
    result
}

/// Three octal digits, the first from 0 to 3, as in the `\\([0-3][0-7][0-7])` of http.cookies
fn octal_escape(rest: &str) -> Option<char> {
    let digits = rest.get(..3)?;
    let mut bytes = digits.bytes();
    let valid = bytes.next().is_some_and(|b| (b'0'..=b'3').contains(&b))
        && bytes.all(|b| (b'0'..=b'7').contains(&b));
    if !valid {
        return None;
    }
    u32::from_str_radix(digits, 8).ok().and_then(char::from_u32)
}

impl FromRequestParts<AppState> for AdminMember {
    type Rejection = ApiError;

    async fn from_request_parts(parts: &mut Parts, state: &AppState) -> Result<Self, ApiError> {
        let CurrentMember { member, cookie } =
            CurrentMember::from_request_parts(parts, state).await?;
        if !member.is_admin() {
            return Err(AppError::Forbidden("Admin access required").into());
        }
        Ok(Self { member, cookie })
    }
}

#[cfg(test)]
mod tests {
    use axum::http::HeaderValue;

    use super::*;

    fn headers(name: axum::http::HeaderName, value: &str) -> HeaderMap {
        let mut headers = HeaderMap::new();
        headers.insert(name, HeaderValue::from_str(value).unwrap());
        headers
    }

    #[test]
    fn bearer_scheme_in_any_case() {
        assert_eq!(
            bearer_token(&headers(AUTHORIZATION, "bEaReR  abc ")).as_deref(),
            Some("abc")
        );
        assert_eq!(bearer_token(&headers(AUTHORIZATION, "Bearer ")), None);
        assert_eq!(bearer_token(&headers(AUTHORIZATION, "Basic abc")), None);
        assert_eq!(bearer_token(&headers(AUTHORIZATION, "Bearer")), None);
    }

    #[test]
    fn cookies_are_parsed_like_starlette() {
        let cookies = parse_cookies(r#" a = 1 ;b="x\"y\073";flag; a=2;c="#);
        assert_eq!(cookie(&cookies, "a"), Some("2"));
        assert_eq!(cookie(&cookies, "b"), Some("x\"y;"));
        assert_eq!(cookie(&cookies, ""), Some("flag"));
        assert_eq!(cookie(&cookies, "c"), None);
    }
}
