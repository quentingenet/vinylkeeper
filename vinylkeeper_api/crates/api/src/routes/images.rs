//! The cover proxy (app/endpoints/images.py): public, no session read

use axum::extract::State;
use axum::http::header::{ACCEPT, CACHE_CONTROL, CONTENT_TYPE, ETAG, VARY};
use axum::http::{HeaderMap, HeaderValue};
use axum::response::{IntoResponse, Response};
use md5::{Digest, Md5};
use serde_json::Value;
use vinylkeeper_application::images::CoverRequest;
use vinylkeeper_domain::images::DEFAULT_QUALITY;

use crate::error::ApiError;
use crate::lax;
use crate::query::QueryParams;
use crate::state::AppState;

/// `GET /api/images/proxy?src=&w=&h=&q=&cache=`: WebP when the Accept header names it, JPEG
/// otherwise. The ETag is the md5 of the bytes sent; no conditional request is answered with a
/// 304, as with the StreamingResponse of FastAPI.
pub async fn proxy(
    State(state): State<AppState>,
    headers: HeaderMap,
    params: QueryParams,
) -> Result<Response, ApiError> {
    let request = CoverRequest {
        src: params.required_text("src")?.to_owned(),
        width: required_positive(&params, "w")?,
        height: required_positive(&params, "h")?,
        quality: params.int_within("q", DEFAULT_QUALITY, 1..=100)?,
        accept_webp: accepts_webp(&headers),
        cacheable: match params.text("cache") {
            None => false,
            Some(text) => lax::bool_value(&Value::from(text)).ok_or_else(ApiError::validation)?,
        },
    };
    let cover = state.covers.cover(&request).await?;
    let etag = Md5::digest(&cover.data)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect::<String>();
    let mut response = cover.data.into_response();
    let headers = response.headers_mut();
    headers.insert(
        CONTENT_TYPE,
        HeaderValue::from_static(cover.format.content_type()),
    );
    headers.insert(
        CACHE_CONTROL,
        header(format!("public, max-age={}", state.cover_lifetime_seconds)),
    );
    headers.insert(ETAG, header(format!("\"{etag}\"")));
    headers.insert(VARY, HeaderValue::from_static("Accept"));
    Ok(response)
}

/// `Query(..., gt=0)`
fn required_positive(params: &QueryParams, name: &str) -> Result<i64, ApiError> {
    params
        .optional_int(name, 1..=i64::MAX)?
        .ok_or_else(ApiError::validation)
}

/// `"image/webp" in request.headers.get("accept", "").lower()`, on the first Accept header
fn accepts_webp(headers: &HeaderMap) -> bool {
    headers.get(ACCEPT).is_some_and(|accept| {
        accept
            .as_bytes()
            .to_ascii_lowercase()
            .windows(b"image/webp".len())
            .any(|window| window == b"image/webp")
    })
}

/// Digits and ASCII only, always a valid header value
fn header(text: String) -> HeaderValue {
    HeaderValue::try_from(text).unwrap_or_else(|_| HeaderValue::from_static(""))
}
