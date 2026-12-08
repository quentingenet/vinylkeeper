//! Session cookies, written as Starlette's set_cookie writes them (_set_cookie, set_token_cookie
//! and set_csrf_cookie in app/utils/auth_utils/auth.py).
//!
//! Starlette fills a Morsel of http.cookies, whose output sorts the attributes by name: Domain,
//! HttpOnly, Max-Age, Path, SameSite, Secure. Outside development the cookies are Secure and
//! SameSite=None on COOKIE_DOMAIN, since the site and the API are on different domains.

use axum::http::HeaderValue;
use axum::http::header::SET_COOKIE;
use axum::response::{IntoResponseParts, ResponseParts};
use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;

use crate::config::CookieSettings;
use crate::error::ApiError;

pub const ACCESS_COOKIE: &str = "access_token";
pub const REFRESH_COOKIE: &str = "refresh_token";
pub const CSRF_COOKIE: &str = "csrf_token";

/// Set-Cookie headers, added in order to a successful response
#[derive(Debug, Default)]
pub struct SetCookies(Vec<HeaderValue>);

impl SetCookies {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn add(
        &mut self,
        settings: &CookieSettings,
        name: &str,
        value: &str,
        max_age: i64,
        http_only: bool,
    ) -> Result<&mut Self, ApiError> {
        self.0
            .push(set_cookie(settings, name, value, max_age, http_only)?);
        Ok(self)
    }

    /// Fresh access, refresh and CSRF cookies of a browser session (set_session_cookies)
    pub fn session(
        settings: &CookieSettings,
        access_token: &str,
        refresh_token: &str,
    ) -> Result<Self, ApiError> {
        let mut cookies = Self::new();
        cookies
            .add(
                settings,
                ACCESS_COOKIE,
                access_token,
                settings.access_max_age,
                true,
            )?
            .add(
                settings,
                REFRESH_COOKIE,
                refresh_token,
                settings.refresh_max_age,
                true,
            )?
            .add(
                settings,
                CSRF_COOKIE,
                &new_csrf_token()?,
                settings.refresh_max_age,
                false,
            )?;
        Ok(cookies)
    }

    /// The three cookies emptied and expired, at logout
    /// These cookies, then the others, in the order they were set
    pub fn then(mut self, others: Self) -> Self {
        self.0.extend(others.0);
        self
    }

    pub fn cleared(settings: &CookieSettings) -> Result<Self, ApiError> {
        let mut cookies = Self::new();
        cookies
            .add(settings, ACCESS_COOKIE, "", 0, true)?
            .add(settings, REFRESH_COOKIE, "", 0, true)?
            .add(settings, CSRF_COOKIE, "", 0, false)?;
        Ok(cookies)
    }
}

impl From<Option<HeaderValue>> for SetCookies {
    fn from(cookie: Option<HeaderValue>) -> Self {
        Self(cookie.into_iter().collect())
    }
}

impl IntoResponseParts for SetCookies {
    type Error = std::convert::Infallible;

    fn into_response_parts(self, mut parts: ResponseParts) -> Result<ResponseParts, Self::Error> {
        for cookie in self.0 {
            parts.headers_mut().append(SET_COOKIE, cookie);
        }
        Ok(parts)
    }
}

/// secrets.token_urlsafe(32): 32 random bytes in URL-safe base64 without padding
pub fn new_csrf_token() -> Result<String, ApiError> {
    let mut bytes = [0u8; 32];
    getrandom::fill(&mut bytes).map_err(|error| {
        ApiError::unhandled(format_args!("No randomness for a CSRF token: {error}"))
    })?;
    Ok(URL_SAFE_NO_PAD.encode(bytes))
}

/// One Set-Cookie header, attributes in the order of Morsel.OutputString
pub fn set_cookie(
    settings: &CookieSettings,
    name: &str,
    value: &str,
    max_age: i64,
    http_only: bool,
) -> Result<HeaderValue, ApiError> {
    let mut cookie = format!("{name}={}", quote(value));
    if settings.secure
        && let Some(domain) = &settings.domain
    {
        cookie.push_str(&format!("; Domain={domain}"));
    }
    if http_only {
        cookie.push_str("; HttpOnly");
    }
    cookie.push_str(&format!("; Max-Age={max_age}; Path=/"));
    if settings.secure {
        cookie.push_str("; SameSite=none; Secure");
    } else {
        cookie.push_str("; SameSite=lax");
    }
    HeaderValue::try_from(cookie)
        .map_err(|error| ApiError::unhandled(format_args!("Invalid cookie {name}: {error}")))
}

/// Characters http.cookies leaves unquoted
fn is_legal(c: char) -> bool {
    c.is_ascii_alphanumeric() || "!#$%&'*+-.^_`|~:".contains(c)
}

/// http.cookies._quote: a value of legal characters stays as it is, any other (the empty one
/// included) goes in double quotes, with `"` and `\` escaped and the other bytes in octal
fn quote(value: &str) -> String {
    if !value.is_empty() && value.chars().all(is_legal) {
        return value.to_owned();
    }
    let mut quoted = String::from("\"");
    for c in value.chars() {
        match c {
            '"' => quoted.push_str("\\\""),
            '\\' => quoted.push_str("\\\\"),
            c if is_legal(c) || " ()/<=>?@[]{}".contains(c) => quoted.push(c),
            c if u32::from(c) < 256 => quoted.push_str(&format!("\\{:03o}", u32::from(c))),
            c => quoted.push(c),
        }
    }
    quoted.push('"');
    quoted
}

#[cfg(test)]
mod tests {
    use super::*;

    fn production() -> CookieSettings {
        CookieSettings {
            secure: true,
            domain: Some("example.org".to_owned()),
            access_max_age: 1200,
            refresh_max_age: 86_400,
        }
    }

    #[test]
    fn cookies_match_starlette() {
        assert_eq!(
            set_cookie(&production(), "access_token", "a.b-c_d", 1200, true).unwrap(),
            "access_token=a.b-c_d; Domain=example.org; HttpOnly; Max-Age=1200; Path=/; SameSite=none; Secure"
        );
        let local = CookieSettings {
            secure: false,
            domain: None,
            access_max_age: 1200,
            refresh_max_age: 86_400,
        };
        assert_eq!(
            set_cookie(&local, "csrf_token", "abc", 86_400, false).unwrap(),
            "csrf_token=abc; Max-Age=86400; Path=/; SameSite=lax"
        );
    }

    #[test]
    fn values_are_quoted_like_http_cookies() {
        assert_eq!(quote(""), "\"\"");
        assert_eq!(quote("abc-_.~"), "abc-_.~");
        assert_eq!(quote("a b;\"\\é"), "\"a b\\073\\\"\\\\\\351\"");
    }

    #[test]
    fn csrf_tokens_have_the_length_of_token_urlsafe() {
        let token = new_csrf_token().unwrap();
        assert_eq!(token.len(), 43);
        assert!(
            token
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
        );
    }
}
