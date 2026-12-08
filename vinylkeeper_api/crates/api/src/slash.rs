//! Fallback when no route has the requested path. Like Starlette (redirect_slashes), the path is
//! tried again with the trailing slash added or removed. If a route has it, whatever the method,
//! the answer is a 307 to that path. Otherwise it is the routing 404.
//!
//! The Location is built like Starlette's from the scheme, the Host header, the decoded path and
//! the raw query, then quoted with the same safe characters. The scheme comes from the
//! X-Forwarded-Proto header sent by NGINX. FastAPI writes http and NGINX rewrites it to https
//! (`proxy_redirect http:// https://`), so the client gets the same URL.

use axum::extract::Request;
use axum::http::header::{HOST, LOCATION};
use axum::http::{HeaderMap, HeaderValue, StatusCode, Uri};
use axum::response::{IntoResponse, Response};
use percent_encoding::percent_decode_str;

use crate::error::ApiError;
use crate::routing::KnownPaths;

pub fn redirect_or_not_found(paths: &KnownPaths, request: &Request) -> Response {
    let path = decoded_path(request.uri());
    let Some(other) = other_spelling(&path) else {
        return ApiError::not_found_route().into_response();
    };
    if !paths.contains(&other) {
        return ApiError::not_found_route().into_response();
    }
    let location = location(request.headers(), &other, request.uri().query());
    // After quoting the URL is printable ASCII, so this never fails
    match HeaderValue::try_from(location) {
        Ok(location) => (StatusCode::TEMPORARY_REDIRECT, [(LOCATION, location)]).into_response(),
        Err(_) => ApiError::not_found_route().into_response(),
    }
}

/// Percent-decoded path with invalid UTF-8 replaced, as uvicorn gives it to Starlette
pub fn decoded_path(uri: &Uri) -> String {
    percent_decode_str(uri.path())
        .decode_utf8_lossy()
        .into_owned()
}

/// `/a/` gives `/a` and `/a` gives `/a/`. All trailing slashes are removed, like Python's
/// `rstrip("/")`. The root path is left alone.
fn other_spelling(path: &str) -> Option<String> {
    if path == "/" {
        return None;
    }
    if path.ends_with('/') {
        Some(path.trim_end_matches('/').to_owned())
    } else {
        Some(format!("{path}/"))
    }
}

fn location(headers: &HeaderMap, path: &str, query: Option<&str>) -> String {
    let scheme = match headers.get("x-forwarded-proto") {
        Some(proto) if proto == "https" => "https",
        _ => "http",
    };
    let mut url = match headers.get(HOST) {
        Some(host) => format!("{scheme}://{}{path}", latin1(host.as_bytes())),
        // No Host header (never the case behind NGINX), so the Location is relative
        None => path.to_owned(),
    };
    if let Some(query) = query.filter(|query| !query.is_empty()) {
        url.push('?');
        url.push_str(query);
    }
    quote(&url)
}

/// Starlette decodes header values as latin-1
fn latin1(bytes: &[u8]) -> String {
    bytes.iter().map(|&byte| char::from(byte)).collect()
}

/// Same as Python's `urllib.parse.quote(url, safe=":/%#?=@[]!$&'()*+,;")` used by Starlette's
/// RedirectResponse. Letters, digits, `_.-~` and the safe characters are kept, every other byte of
/// the UTF-8 text becomes `%XX`.
fn quote(text: &str) -> String {
    const SAFE: &[u8] = b"_.-~:/%#?=@[]!$&'()*+,;";
    let mut quoted = String::with_capacity(text.len());
    for &byte in text.as_bytes() {
        if byte.is_ascii_alphanumeric() || SAFE.contains(&byte) {
            quoted.push(char::from(byte));
        } else {
            quoted.push_str(&format!("%{byte:02X}"));
        }
    }
    quoted
}

#[cfg(test)]
mod tests {
    use axum::body::Body;
    use axum::routing::get;

    use super::*;
    use crate::routing::ApiRouter;

    fn request(method: &str, uri: &str) -> Request {
        Request::builder()
            .method(method)
            .uri(uri)
            .header(HOST, "api.example.org")
            .body(Body::empty())
            .unwrap()
    }

    #[test]
    fn redirects_to_the_path_with_a_slash_keeping_the_query() {
        // FastAPI answers 307 to both GET and POST /api/collections
        let router: ApiRouter = ApiRouter::new().route("/api/collections/", get(|| async {}));
        let (_, paths) = router.into_parts();
        for method in ["GET", "POST"] {
            let response =
                redirect_or_not_found(&paths, &request(method, "/api/collections?page=2&sort=a"));
            assert_eq!(response.status(), StatusCode::TEMPORARY_REDIRECT);
            assert_eq!(
                response.headers()[LOCATION],
                "http://api.example.org/api/collections/?page=2&sort=a"
            );
            assert!(response.headers().get("content-type").is_none());
        }
        let response = redirect_or_not_found(&paths, &request("GET", "/nope"));
        assert_eq!(response.status(), StatusCode::NOT_FOUND);
    }

    #[test]
    fn the_other_spelling_toggles_the_trailing_slash() {
        assert_eq!(other_spelling("/health").as_deref(), Some("/health/"));
        assert_eq!(other_spelling("/health/").as_deref(), Some("/health"));
        assert_eq!(other_spelling("/health///").as_deref(), Some("/health"));
        assert_eq!(other_spelling("/"), None);
    }

    #[test]
    fn quote_matches_python() {
        // Expected values computed with Python's urllib.parse.quote
        assert_eq!(quote("http://h/a b?x=1&y=é"), "http://h/a%20b?x=1&y=%C3%A9");
        assert_eq!(quote("/a\"<>{}|^`"), "/a%22%3C%3E%7B%7D%7C%5E%60");
        assert_eq!(quote("/%41~_.-"), "/%41~_.-");
    }

    #[test]
    fn the_path_is_decoded_before_routing() {
        let uri: Uri = "/caf%C3%A9/%FF".parse().unwrap();
        assert_eq!(decoded_path(&uri), "/café/\u{FFFD}");
    }

    #[test]
    fn the_scheme_follows_nginx() {
        let mut headers = HeaderMap::new();
        headers.insert(HOST, HeaderValue::from_static("api.example.org"));
        assert_eq!(
            location(&headers, "/health", None),
            "http://api.example.org/health"
        );
        headers.insert("x-forwarded-proto", HeaderValue::from_static("https"));
        assert_eq!(
            location(&headers, "/a/", Some("page=2")),
            "https://api.example.org/a/?page=2"
        );
    }
}
