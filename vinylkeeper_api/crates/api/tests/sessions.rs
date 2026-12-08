#![allow(clippy::unwrap_used)]
//! Sessions refused before any query. The cases that need members in the database are in
//! guards.rs.

mod common;

use axum::http::{StatusCode, header};
use serde_json::{Value, json};

const ALICE: &str = "11111111-1111-4111-8111-111111111111";

fn token(claims: Value) -> String {
    common::signed(&claims)
}

async fn refusal(uri: &str, headers: &[(&str, &str)]) -> (common::Answer, String) {
    let answer = common::call("GET", uri, headers).await;
    assert_eq!(answer.status, StatusCode::UNAUTHORIZED);
    assert!(answer.headers.get(header::SET_COOKIE).is_none());
    let body: Value = serde_json::from_slice(&answer.body).unwrap();
    assert_eq!(body["code"], 1004);
    assert_eq!(body["details"], json!({}));
    let message = body["message"].as_str().unwrap().to_owned();
    (answer, message)
}

#[tokio::test]
async fn an_unreadable_token_is_refused() {
    let (answer, message) = refusal(
        "/api/atlas/map",
        &[
            ("authorization", "Bearer not-a-token"),
            ("origin", "https://example.org"),
        ],
    )
    .await;
    assert_eq!(message, "Invalid token");
    // A 401 is an answer of the app, so it keeps the CORS headers
    assert_eq!(
        answer.headers[header::ACCESS_CONTROL_ALLOW_ORIGIN],
        "https://example.org"
    );
}

#[tokio::test]
async fn a_refresh_token_is_not_an_access_token() {
    let refresh = token(json!({"sub": ALICE, "type": "refresh", "exp": common::in_one_hour()}));
    let (_, message) = refusal(
        "/api/atlas/map",
        &[("authorization", &format!("Bearer {refresh}"))],
    )
    .await;
    assert_eq!(message, "Invalid token type");
}

#[tokio::test]
async fn an_expired_cookie_is_refused_without_a_csrf_cookie() {
    let expired = token(json!({"sub": ALICE, "type": "access", "exp": 1_000_000_000}));
    let (_, message) = refusal(
        "/api/atlas/map",
        &[("cookie", &format!("access_token={expired}"))],
    )
    .await;
    assert_eq!(message, "Invalid token");
}

#[tokio::test]
async fn the_session_is_checked_before_the_query() {
    let (_, message) = refusal(
        "/api/atlas/by-location?country=France",
        &[("authorization", "Bearer not-a-token")],
    )
    .await;
    assert_eq!(message, "Invalid token");
}
