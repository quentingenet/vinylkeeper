//! CORS handled like the CORSMiddleware of Starlette 1.10 with the settings of
//! app/core/security.py. tower-http's CorsLayer answers differently in ways clients can see, so
//! it is not used. With Starlette a refused preflight gets a 400 with a text body, every response
//! gets `Vary: Origin`, and the credentials and exposed headers are sent even to an origin that
//! is not allowed.
//!
//! In Starlette the handler of unhandled exceptions sits outside this middleware, so that 500
//! has no CORS header and no Vary. Responses marked `Unhandled` are left as they are. A layer that
//! turns panics into a 500 must be added outside this one.

use std::sync::Arc;

use axum::extract::{Request, State};
use axum::http::header::{
    ACCESS_CONTROL_ALLOW_CREDENTIALS, ACCESS_CONTROL_ALLOW_HEADERS, ACCESS_CONTROL_ALLOW_METHODS,
    ACCESS_CONTROL_ALLOW_ORIGIN, ACCESS_CONTROL_EXPOSE_HEADERS, ACCESS_CONTROL_MAX_AGE,
    ACCESS_CONTROL_REQUEST_HEADERS, ACCESS_CONTROL_REQUEST_METHOD, ORIGIN, VARY,
};
use axum::http::{HeaderMap, HeaderName, HeaderValue, Method, StatusCode};
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};

use crate::error::Unhandled;

const ALLOWED_METHODS: [&str; 6] = ["GET", "POST", "PUT", "PATCH", "DELETE", "OPTIONS"];
const ALLOWED_METHODS_VALUE: &str = "GET, POST, PUT, PATCH, DELETE, OPTIONS";
/// Headers of security.py plus the four safelisted ones Starlette adds, in Python's sort order
const ALLOWED_HEADERS_VALUE: &str = "Accept, Accept-Language, Access-Control-Request-Headers, \
    Access-Control-Request-Method, Authorization, Content-Language, Content-Type, Cookie, Origin, \
    X-CSRF-Token, X-Requested-With";
const EXPOSED_HEADERS_VALUE: &str = "Content-Type, Authorization, Set-Cookie";
const MAX_AGE_SECONDS: &str = "3600";
const PREFLIGHT_VARY: &str = "Origin, Access-Control-Request-Method, \
    Access-Control-Request-Headers, Access-Control-Request-Private-Network";
const REQUEST_PRIVATE_NETWORK: HeaderName =
    HeaderName::from_static("access-control-request-private-network");

pub struct CorsPolicy {
    allowed_origins: Vec<String>,
    /// ALLOWED_HEADERS_VALUE in lower case, for the preflight check
    allowed_headers: Vec<String>,
}

impl CorsPolicy {
    pub fn new(allowed_origins: Vec<String>) -> Self {
        let allowed_headers = ALLOWED_HEADERS_VALUE
            .split(", ")
            .map(str::to_ascii_lowercase)
            .collect();
        Self {
            allowed_origins,
            allowed_headers,
        }
    }

    /// Case sensitive, so `HTTPS://example.org` is refused
    fn allows_origin(&self, origin: &HeaderValue) -> bool {
        self.allowed_origins
            .iter()
            .any(|allowed| allowed.as_bytes() == origin.as_bytes())
    }

    fn allows_method(requested: &HeaderValue) -> bool {
        // Case sensitive like Starlette, so "post" is refused
        ALLOWED_METHODS
            .iter()
            .any(|method| method.as_bytes() == requested.as_bytes())
    }

    /// Each comma separated name is trimmed and lowercased before the check. An empty item
    /// ("a,,b") is refused, as in Starlette.
    fn allows_headers(&self, requested: &HeaderValue) -> bool {
        let Ok(requested) = requested.to_str() else {
            return false;
        };
        requested.split(',').all(|name| {
            let name = name.trim().to_ascii_lowercase();
            self.allowed_headers.contains(&name)
        })
    }

    /// 200 "OK", or 400 with a text listing every failed check
    fn preflight(&self, origin: &HeaderValue, request_headers: &HeaderMap) -> Response {
        let mut failures = Vec::new();
        let origin_allowed = self.allows_origin(origin);
        if !origin_allowed {
            failures.push("origin");
        }
        let method_allowed = request_headers
            .get(ACCESS_CONTROL_REQUEST_METHOD)
            .is_some_and(Self::allows_method);
        if !method_allowed {
            failures.push("method");
        }
        if let Some(requested) = request_headers.get(ACCESS_CONTROL_REQUEST_HEADERS)
            && !self.allows_headers(requested)
        {
            failures.push("headers");
        }
        if request_headers.contains_key(REQUEST_PRIVATE_NETWORK) {
            failures.push("private-network");
        }

        let (status, body) = if failures.is_empty() {
            (StatusCode::OK, "OK".to_owned())
        } else {
            (
                StatusCode::BAD_REQUEST,
                format!("Disallowed CORS {}", failures.join(", ")),
            )
        };
        // A String body gets the same content type as PlainTextResponse
        let mut response = (status, body).into_response();
        let headers = response.headers_mut();
        headers.insert(VARY, HeaderValue::from_static(PREFLIGHT_VARY));
        headers.insert(
            ACCESS_CONTROL_ALLOW_METHODS,
            HeaderValue::from_static(ALLOWED_METHODS_VALUE),
        );
        headers.insert(
            ACCESS_CONTROL_MAX_AGE,
            HeaderValue::from_static(MAX_AGE_SECONDS),
        );
        headers.insert(
            ACCESS_CONTROL_ALLOW_HEADERS,
            HeaderValue::from_static(ALLOWED_HEADERS_VALUE),
        );
        headers.insert(
            ACCESS_CONTROL_ALLOW_CREDENTIALS,
            HeaderValue::from_static("true"),
        );
        if origin_allowed {
            headers.insert(ACCESS_CONTROL_ALLOW_ORIGIN, origin.clone());
        }
        response
    }

    fn decorate(&self, origin: Option<&HeaderValue>, headers: &mut HeaderMap) {
        if let Some(origin) = origin {
            headers.insert(
                ACCESS_CONTROL_ALLOW_CREDENTIALS,
                HeaderValue::from_static("true"),
            );
            headers.insert(
                ACCESS_CONTROL_EXPOSE_HEADERS,
                HeaderValue::from_static(EXPOSED_HEADERS_VALUE),
            );
            if self.allows_origin(origin) {
                headers.insert(ACCESS_CONTROL_ALLOW_ORIGIN, origin.clone());
            }
        }
        add_vary_origin(headers);
    }
}

/// Adds Origin to the existing Vary values and merges them into one header, like Starlette
fn add_vary_origin(headers: &mut HeaderMap) {
    let mut values: Vec<&[u8]> = headers.get_all(VARY).iter().map(|v| v.as_bytes()).collect();
    values.push(b"Origin");
    // Valid header values joined with ", " stay valid
    if let Ok(vary) = HeaderValue::from_bytes(&values.join(&b", "[..])) {
        headers.insert(VARY, vary);
    }
}

/// Preflights are answered here before routing, even on unknown paths. Other requests go on and
/// their response gets the CORS headers.
pub async fn cors(State(policy): State<Arc<CorsPolicy>>, request: Request, next: Next) -> Response {
    let origin = request.headers().get(ORIGIN).cloned();
    if let Some(origin) = &origin
        && request.method() == Method::OPTIONS
        && request
            .headers()
            .contains_key(ACCESS_CONTROL_REQUEST_METHOD)
    {
        return policy.preflight(origin, request.headers());
    }
    let mut response = next.run(request).await;
    if response.extensions().get::<Unhandled>().is_none() {
        policy.decorate(origin.as_ref(), response.headers_mut());
    }
    response
}

#[cfg(test)]
mod tests {
    use super::*;

    fn policy() -> CorsPolicy {
        CorsPolicy::new(vec!["https://example.org".to_owned()])
    }

    #[test]
    fn allowed_headers_are_sorted_like_python() {
        let names: Vec<&str> = ALLOWED_HEADERS_VALUE.split(", ").collect();
        let mut sorted = names.clone();
        sorted.sort_unstable();
        assert_eq!(names, sorted);
        assert_eq!(ALLOWED_METHODS.join(", "), ALLOWED_METHODS_VALUE);
    }

    #[test]
    fn requested_headers_are_checked_without_case() {
        let policy = policy();
        let ok = HeaderValue::from_static("Content-Type, X-CSRF-TOKEN");
        assert!(policy.allows_headers(&ok));
        assert!(!policy.allows_headers(&HeaderValue::from_static("x-foo")));
        assert!(!policy.allows_headers(&HeaderValue::from_static("accept,,cookie")));
    }

    #[test]
    fn vary_origin_is_appended_to_an_existing_vary() {
        let mut headers = HeaderMap::new();
        headers.append(VARY, HeaderValue::from_static("Accept-Encoding"));
        headers.append(VARY, HeaderValue::from_static("Cookie"));
        add_vary_origin(&mut headers);
        assert_eq!(headers.get_all(VARY).iter().count(), 1);
        assert_eq!(headers[VARY], "Accept-Encoding, Cookie, Origin");
    }
}
