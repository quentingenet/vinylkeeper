#![allow(clippy::unwrap_used)]
//! CORS answers and trailing slash redirects: the behaviour of Starlette's CORSMiddleware and
//! redirect_slashes, which the web app and the mobile apps rely on. Status, body and headers must
//! match exactly, except content-length which the server sets. The allowed origins are those of
//! common::ALLOWED_ORIGINS.

mod common;

use std::collections::BTreeMap;

use axum::http::{HeaderMap, header};

const ALLOWED: &str = "https://example.org";
const EXPOSED: &str = "Content-Type, Authorization, Set-Cookie";
const JSON: &str = "application/json";
const OK: &str = r#"{"status":"ok"}"#;
const NOT_FOUND: &str = r#"{"code":9998,"message":"Not Found","details":{}}"#;
const NOT_ALLOWED: &str = r#"{"code":9998,"message":"Method Not Allowed","details":{}}"#;

type Headers = BTreeMap<String, String>;

fn headers(pairs: &[(&str, &str)]) -> Headers {
    pairs
        .iter()
        .map(|(name, value)| ((*name).to_owned(), (*value).to_owned()))
        .collect()
}

/// A JSON answer, with the CORS headers when the origin is allowed
fn simple(origin: Option<&str>) -> Headers {
    let mut expected = headers(&[("content-type", JSON), ("vary", "Origin")]);
    if let Some(origin) = origin {
        expected.extend(headers(&[
            ("access-control-allow-credentials", "true"),
            ("access-control-expose-headers", EXPOSED),
        ]));
        if !origin.is_empty() {
            expected.extend(headers(&[("access-control-allow-origin", origin)]));
        }
    }
    expected
}

/// The answer to a preflight, the origin echoed only when it is allowed
fn preflight(origin: Option<&str>) -> Headers {
    let mut expected = headers(&[
        (
            "vary",
            "Origin, Access-Control-Request-Method, Access-Control-Request-Headers, \
             Access-Control-Request-Private-Network",
        ),
        (
            "access-control-allow-methods",
            "GET, POST, PUT, PATCH, DELETE, OPTIONS",
        ),
        ("access-control-max-age", "3600"),
        (
            "access-control-allow-headers",
            "Accept, Accept-Language, Access-Control-Request-Headers, \
             Access-Control-Request-Method, Authorization, Content-Language, Content-Type, \
             Cookie, Origin, X-CSRF-Token, X-Requested-With",
        ),
        ("access-control-allow-credentials", "true"),
        ("content-type", "text/plain; charset=utf-8"),
    ]);
    if let Some(origin) = origin {
        expected.extend(headers(&[("access-control-allow-origin", origin)]));
    }
    expected
}

fn redirect(location: &str) -> Headers {
    headers(&[("location", location), ("vary", "Origin")])
}

struct Case {
    name: &'static str,
    method: &'static str,
    path: &'static str,
    request: &'static [(&'static str, &'static str)],
    status: u16,
    headers: Headers,
    body: &'static str,
}

fn cases() -> Vec<Case> {
    let case = |name, method, path, request, status, headers, body| Case {
        name,
        method,
        path,
        request,
        status,
        headers,
        body,
    };
    // An empty origin in simple(): a refused origin gets the other CORS headers, not this one
    let refused = Some("");
    vec![
        case(
            "get_allowed",
            "GET",
            "/health",
            &[("origin", ALLOWED)],
            200,
            simple(Some(ALLOWED)),
            OK,
        ),
        case(
            "get_allowed_capacitor",
            "GET",
            "/health",
            &[("origin", "capacitor://localhost")],
            200,
            simple(Some("capacitor://localhost")),
            OK,
        ),
        case(
            "get_disallowed",
            "GET",
            "/health",
            &[("origin", "https://evil.example")],
            200,
            simple(refused),
            OK,
        ),
        // Origins are compared case sensitively
        case(
            "get_origin_case",
            "GET",
            "/health",
            &[("origin", "HTTPS://example.org")],
            200,
            simple(refused),
            OK,
        ),
        case(
            "get_no_origin",
            "GET",
            "/health",
            &[],
            200,
            simple(None),
            OK,
        ),
        case(
            "not_found_allowed",
            "GET",
            "/nope",
            &[("origin", ALLOWED)],
            404,
            simple(Some(ALLOWED)),
            NOT_FOUND,
        ),
        case(
            "method_not_allowed_allowed",
            "POST",
            "/health",
            &[("origin", ALLOWED)],
            405,
            simple(Some(ALLOWED)),
            NOT_ALLOWED,
        ),
        // The server drops HEAD bodies on the wire, so the body is not compared
        case(
            "head_allowed",
            "HEAD",
            "/health",
            &[("origin", ALLOWED)],
            405,
            simple(Some(ALLOWED)),
            "",
        ),
        // Without Access-Control-Request-Method, OPTIONS is a plain request
        case(
            "options_origin_no_acrm",
            "OPTIONS",
            "/health",
            &[("origin", ALLOWED)],
            405,
            simple(Some(ALLOWED)),
            NOT_ALLOWED,
        ),
        case(
            "preflight_no_origin",
            "OPTIONS",
            "/health",
            &[("access-control-request-method", "GET")],
            405,
            simple(None),
            NOT_ALLOWED,
        ),
        case(
            "preflight_ok",
            "OPTIONS",
            "/api/collections/",
            &[
                ("origin", ALLOWED),
                ("access-control-request-method", "POST"),
                (
                    "access-control-request-headers",
                    "content-type,x-csrf-token",
                ),
            ],
            200,
            preflight(Some(ALLOWED)),
            "OK",
        ),
        case(
            "preflight_ok_no_req_headers",
            "OPTIONS",
            "/health",
            &[
                ("origin", ALLOWED),
                ("access-control-request-method", "GET"),
            ],
            200,
            preflight(Some(ALLOWED)),
            "OK",
        ),
        case(
            "preflight_ok_unknown_path",
            "OPTIONS",
            "/nope",
            &[
                ("origin", ALLOWED),
                ("access-control-request-method", "GET"),
            ],
            200,
            preflight(Some(ALLOWED)),
            "OK",
        ),
        case(
            "preflight_mixed_case_headers",
            "OPTIONS",
            "/health",
            &[
                ("origin", ALLOWED),
                ("access-control-request-method", "GET"),
                (
                    "access-control-request-headers",
                    "Content-Type, X-CSRF-TOKEN",
                ),
            ],
            200,
            preflight(Some(ALLOWED)),
            "OK",
        ),
        case(
            "preflight_bad_origin",
            "OPTIONS",
            "/health",
            &[
                ("origin", "https://evil.example"),
                ("access-control-request-method", "GET"),
            ],
            400,
            preflight(None),
            "Disallowed CORS origin",
        ),
        case(
            "preflight_bad_header",
            "OPTIONS",
            "/health",
            &[
                ("origin", ALLOWED),
                ("access-control-request-method", "GET"),
                ("access-control-request-headers", "x-foo"),
            ],
            400,
            preflight(Some(ALLOWED)),
            "Disallowed CORS headers",
        ),
        case(
            "preflight_empty_header_item",
            "OPTIONS",
            "/health",
            &[
                ("origin", ALLOWED),
                ("access-control-request-method", "GET"),
                ("access-control-request-headers", "content-type,,accept"),
            ],
            400,
            preflight(Some(ALLOWED)),
            "Disallowed CORS headers",
        ),
        case(
            "preflight_bad_method",
            "OPTIONS",
            "/health",
            &[
                ("origin", ALLOWED),
                ("access-control-request-method", "TRACE"),
            ],
            400,
            preflight(Some(ALLOWED)),
            "Disallowed CORS method",
        ),
        case(
            "preflight_lowercase_method",
            "OPTIONS",
            "/health",
            &[
                ("origin", ALLOWED),
                ("access-control-request-method", "post"),
            ],
            400,
            preflight(Some(ALLOWED)),
            "Disallowed CORS method",
        ),
        case(
            "preflight_private_network",
            "OPTIONS",
            "/health",
            &[
                ("origin", ALLOWED),
                ("access-control-request-method", "GET"),
                ("access-control-request-private-network", "true"),
            ],
            400,
            preflight(Some(ALLOWED)),
            "Disallowed CORS private-network",
        ),
        case(
            "preflight_bad_all",
            "OPTIONS",
            "/health",
            &[
                ("origin", "https://evil.example"),
                ("access-control-request-method", "TRACE"),
                ("access-control-request-headers", "x-foo"),
            ],
            400,
            preflight(None),
            "Disallowed CORS origin, method, headers",
        ),
        case(
            "redirect_strip",
            "GET",
            "/health/",
            &[("host", "api.example.org")],
            307,
            redirect("http://api.example.org/health"),
            "",
        ),
        case(
            "redirect_many_slashes",
            "GET",
            "/health///",
            &[("host", "api.example.org")],
            307,
            redirect("http://api.example.org/health"),
            "",
        ),
        case(
            "redirect_add_query",
            "GET",
            "/api/collections?page=2&sort=a",
            &[("host", "api.example.org"), ("origin", ALLOWED)],
            307,
            {
                let mut expected = simple(Some(ALLOWED));
                expected.remove("content-type");
                expected.extend(redirect(
                    "http://api.example.org/api/collections/?page=2&sort=a",
                ));
                expected
            },
            "",
        ),
        case(
            "redirect_post",
            "POST",
            "/api/collections",
            &[("host", "api.example.org")],
            307,
            redirect("http://api.example.org/api/collections/"),
            "",
        ),
        case(
            "redirect_post_strip",
            "POST",
            "/health/",
            &[("host", "api.example.org")],
            307,
            redirect("http://api.example.org/health"),
            "",
        ),
        case(
            "redirect_head_strip",
            "HEAD",
            "/health/",
            &[("host", "api.example.org")],
            307,
            redirect("http://api.example.org/health"),
            "",
        ),
        // Behind NGINX: the scheme comes from X-Forwarded-Proto, see slash.rs
        case(
            "redirect_forwarded",
            "GET",
            "/health/",
            &[("host", "api.example.org"), ("x-forwarded-proto", "https")],
            307,
            redirect("https://api.example.org/health"),
            "",
        ),
        case(
            "redirect_unknown",
            "GET",
            "/nope/",
            &[("host", "api.example.org")],
            404,
            simple(None),
            NOT_FOUND,
        ),
    ]
}

fn headers_of(answer: &HeaderMap) -> Headers {
    answer
        .iter()
        .filter(|(name, _)| *name != header::CONTENT_LENGTH)
        .map(|(name, value)| (name.to_string(), value.to_str().unwrap().to_owned()))
        .collect()
}

#[tokio::test]
async fn cors_and_redirects_answer_like_starlette() {
    let mut failures = Vec::new();
    for case in cases() {
        let answer = common::call(case.method, case.path, case.request).await;
        let actual = headers_of(&answer.headers);
        let body_matches = case.method == "HEAD" || answer.body == case.body.as_bytes();
        if answer.status.as_u16() != case.status || actual != case.headers || !body_matches {
            failures.push(format!(
                "{}: got {} {actual:?} {:?}\n   expected {} {:?} {:?}",
                case.name,
                answer.status,
                String::from_utf8_lossy(&answer.body),
                case.status,
                case.headers,
                case.body
            ));
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}
