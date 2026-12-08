#![allow(clippy::unwrap_used)]
//! Expected answers recorded on the FastAPI backend (httpx on the ASGI app, 06/12/2026).

mod common;

use axum::http::{StatusCode, header};
use serde_json::{Value, json};

async fn call(method: &str, uri: &str) -> (StatusCode, axum::http::HeaderMap, Vec<u8>) {
    let answer = common::call(method, uri, &[]).await;
    (answer.status, answer.headers, answer.body)
}

fn json_of(body: &[u8]) -> Value {
    serde_json::from_slice(body).unwrap()
}

#[tokio::test]
async fn welcome() {
    let (status, headers, body) = call("GET", "/").await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(headers[header::CONTENT_TYPE], "application/json");
    // Compared byte for byte, key order included
    assert_eq!(body, br#"{"message":"Welcome to the VinylKeeper API"}"#);
}

#[tokio::test]
async fn health() {
    let (status, _, body) = call("GET", "/health").await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body, br#"{"status":"ok"}"#);
}

#[tokio::test]
async fn unknown_path_is_a_routing_404() {
    let (status, headers, body) = call("GET", "/nope").await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    assert_eq!(headers[header::CONTENT_TYPE], "application/json");
    assert_eq!(body, br#"{"code":9998,"message":"Not Found","details":{}}"#);
}

#[tokio::test]
async fn wrong_method_is_a_405_without_allow_header() {
    let (status, headers, body) = call("POST", "/health").await;
    assert_eq!(status, StatusCode::METHOD_NOT_ALLOWED);
    assert!(
        headers.get(header::ALLOW).is_none(),
        "FastAPI sends no Allow header"
    );
    assert_eq!(
        json_of(&body),
        json!({"code": 9998, "message": "Method Not Allowed", "details": {}})
    );
}

#[tokio::test]
async fn head_is_refused_like_fastapi() {
    let (status, headers, _) = call("HEAD", "/health").await;
    assert_eq!(status, StatusCode::METHOD_NOT_ALLOWED);
    assert!(headers.get(header::ALLOW).is_none());
}

#[tokio::test]
async fn options_without_cors_preflight_is_a_405() {
    let (status, _, body) = call("OPTIONS", "/health").await;
    assert_eq!(status, StatusCode::METHOD_NOT_ALLOWED);
    assert_eq!(json_of(&body)["code"], 9998);
}
