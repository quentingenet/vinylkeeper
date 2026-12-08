//! JSON bodies, read as FastAPI reads them (get_request_handler in fastapi/routing.py).
//!
//! FastAPI reads the body before anything else. A body declared as JSON that does not parse is
//! a 422 at once, before the session is checked. A missing body, or a body sent with another
//! content type, is only refused when the fields are validated, after the session.

use axum::body::Bytes;
use axum::extract::{FromRequest, FromRequestParts, Request};
use axum::http::StatusCode;
use axum::http::header::CONTENT_TYPE;
use axum::http::request::Parts;
use serde::de::DeserializeOwned;
use serde_json::Value;

use crate::error::{ApiError, ROUTING_ERROR_CODE};
use crate::session::CurrentMember;
use crate::state::AppState;

/// What FastAPI hands to the validation of the fields
#[derive(Debug, PartialEq)]
pub enum RawBody {
    /// No body at all
    Missing,
    Json(Value),
    /// Bytes sent without a JSON content type. Never a valid object.
    NotJson,
}

/// The body of a route open to everyone (the login form)
pub struct JsonBody<T>(pub T);

impl<T: DeserializeOwned> FromRequest<AppState> for JsonBody<T> {
    type Rejection = ApiError;

    async fn from_request(request: Request, state: &AppState) -> Result<Self, ApiError> {
        let (parts, body) = request.into_parts();
        let bytes = read_bytes(&parts, body, state).await?;
        validate(parse(&parts, &bytes)?).map(Self)
    }
}

async fn read_bytes(
    parts: &Parts,
    body: axum::body::Body,
    state: &AppState,
) -> Result<Bytes, ApiError> {
    Bytes::from_request(Request::from_parts(parts.clone(), body), state)
        .await
        .map_err(|rejection| {
            ApiError::new(
                rejection.status(),
                ROUTING_ERROR_CODE,
                rejection.body_text(),
            )
        })
}

/// The member signed in and the body of their request, checked in the order of FastAPI. The
/// session is that of any member, or that of an admin with AdminMember.
pub struct MemberJson<T, M = CurrentMember> {
    pub session: M,
    pub body: T,
}

impl<T, M> FromRequest<AppState> for MemberJson<T, M>
where
    T: DeserializeOwned,
    M: FromRequestParts<AppState, Rejection = ApiError>,
{
    type Rejection = ApiError;

    async fn from_request(request: Request, state: &AppState) -> Result<Self, ApiError> {
        let (session, raw) = session_and_raw(request, state).await?;
        let body = validate(raw)?;
        Ok(Self { session, body })
    }
}

/// The member and an optional body (`Body(None)`): none sent, or JSON null, is None
pub struct MemberOptionalJson<T, M = CurrentMember> {
    pub session: M,
    pub body: Option<T>,
}

impl<T, M> FromRequest<AppState> for MemberOptionalJson<T, M>
where
    T: DeserializeOwned,
    M: FromRequestParts<AppState, Rejection = ApiError>,
{
    type Rejection = ApiError;

    async fn from_request(request: Request, state: &AppState) -> Result<Self, ApiError> {
        let (session, raw) = session_and_raw(request, state).await?;
        let body = match raw {
            RawBody::Missing | RawBody::Json(Value::Null) => None,
            raw => Some(validate(raw)?),
        };
        Ok(Self { session, body })
    }
}

/// The body read and parsed, then the session: the order of FastAPI
async fn session_and_raw<M>(request: Request, state: &AppState) -> Result<(M, RawBody), ApiError>
where
    M: FromRequestParts<AppState, Rejection = ApiError>,
{
    let (mut parts, body) = request.into_parts();
    let bytes = read_bytes(&parts, body, state).await?;
    let raw = parse(&parts, &bytes)?;
    let session = M::from_request_parts(&mut parts, state).await?;
    Ok((session, raw))
}

/// A body that does not parse as JSON is a 422. One that is not text at all is the 400 that
/// FastAPI gives to any other error while reading it.
pub fn parse(parts: &Parts, bytes: &[u8]) -> Result<RawBody, ApiError> {
    if bytes.is_empty() {
        return Ok(RawBody::Missing);
    }
    if !is_json_content_type(parts) {
        return Ok(RawBody::NotJson);
    }
    let text = decode(bytes).ok_or_else(|| {
        ApiError::routing(
            StatusCode::BAD_REQUEST,
            "There was an error parsing the body",
        )
    })?;
    serde_json::from_str(&text)
        .map(RawBody::Json)
        .map_err(|_| ApiError::validation())
}

/// Every refusal is the same 422, the details of Pydantic are not part of the contract. A
/// Pydantic model is built from an object only, where serde would also take an array in field
/// order.
pub fn validate<T: DeserializeOwned>(raw: RawBody) -> Result<T, ApiError> {
    match raw {
        RawBody::Json(value @ Value::Object(_)) => {
            serde_json::from_value(value).map_err(|_| ApiError::validation())
        }
        RawBody::Json(_) | RawBody::Missing | RawBody::NotJson => Err(ApiError::validation()),
    }
}

/// application/json or application/*+json, parameters ignored. Without a content type FastAPI
/// does not read the body as JSON. A malformed one counts as text/plain, as in email.message.
fn is_json_content_type(parts: &Parts) -> bool {
    let Some(value) = parts.headers.get(CONTENT_TYPE) else {
        return false;
    };
    let value: String = value.as_bytes().iter().map(|&b| char::from(b)).collect();
    let media_type = value
        .split(';')
        .next()
        .unwrap_or_default()
        .trim()
        .to_lowercase();
    let mut pieces = media_type.split('/');
    match (pieces.next(), pieces.next(), pieces.next()) {
        (Some("application"), Some(subtype), None) => {
            subtype == "json" || subtype.ends_with("+json")
        }
        _ => false,
    }
}

/// json.loads on bytes guesses the encoding from the first bytes (json.detect_encoding): UTF-8
/// with or without BOM, UTF-16 and UTF-32. None when the bytes are not text in that encoding.
fn decode(bytes: &[u8]) -> Option<String> {
    match encoding_of(bytes) {
        Encoding::Utf8 => {
            let bytes = bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(bytes);
            String::from_utf8(bytes.to_vec()).ok()
        }
        Encoding::Utf16 { big_endian } => {
            // A byte left over is a truncated character, an error for Python's codec too
            let (pairs, []) = bytes.as_chunks::<2>() else {
                return None;
            };
            let read = if big_endian {
                u16::from_be_bytes
            } else {
                u16::from_le_bytes
            };
            let text = char::decode_utf16(pairs.iter().map(|pair| read(*pair)))
                .collect::<Result<String, _>>()
                .ok()?;
            Some(without_bom(text))
        }
        Encoding::Utf32 { big_endian } => {
            let (quads, []) = bytes.as_chunks::<4>() else {
                return None;
            };
            let read = if big_endian {
                u32::from_be_bytes
            } else {
                u32::from_le_bytes
            };
            let text = quads
                .iter()
                .map(|quad| char::from_u32(read(*quad)))
                .collect::<Option<String>>()?;
            Some(without_bom(text))
        }
    }
}

/// The utf-16 and utf-32 codecs drop the BOM they were detected by. Without one the first
/// character is ASCII, so nothing else is removed.
fn without_bom(text: String) -> String {
    match text.strip_prefix('\u{feff}') {
        Some(rest) => rest.to_owned(),
        None => text,
    }
}

#[derive(Debug, PartialEq)]
enum Encoding {
    Utf8,
    Utf16 { big_endian: bool },
    Utf32 { big_endian: bool },
}

fn encoding_of(bytes: &[u8]) -> Encoding {
    // A BOM first, the UTF-32 ones before UTF-16 since FF FE also starts FF FE 00 00
    if bytes.starts_with(b"\x00\x00\xfe\xff") {
        return Encoding::Utf32 { big_endian: true };
    }
    if bytes.starts_with(b"\xff\xfe\x00\x00") {
        return Encoding::Utf32 { big_endian: false };
    }
    if bytes.starts_with(b"\xfe\xff") {
        return Encoding::Utf16 { big_endian: true };
    }
    if bytes.starts_with(b"\xff\xfe") {
        return Encoding::Utf16 { big_endian: false };
    }
    // Then the zero bytes around the first character, which JSON keeps in ASCII
    match bytes {
        [0, 0, _, _, ..] => Encoding::Utf32 { big_endian: true },
        [0, _, _, _, ..] => Encoding::Utf16 { big_endian: true },
        [_, 0, 0, 0, ..] => Encoding::Utf32 { big_endian: false },
        [_, 0, _, _, ..] => Encoding::Utf16 { big_endian: false },
        [0, _] => Encoding::Utf16 { big_endian: true },
        [_, 0] => Encoding::Utf16 { big_endian: false },
        _ => Encoding::Utf8,
    }
}

#[cfg(test)]
mod tests {
    use axum::http::Request;

    use super::*;

    fn parts(content_type: Option<&str>) -> Parts {
        let mut request = Request::builder();
        if let Some(value) = content_type {
            request = request.header(CONTENT_TYPE, value);
        }
        request.body(()).unwrap().into_parts().0
    }

    #[test]
    fn only_json_content_types_are_parsed() {
        let json = br#"{"a":1}"#;
        for content_type in [
            "application/json",
            "Application/JSON; charset=utf-8",
            "application/merge-patch+json",
        ] {
            assert!(matches!(
                parse(&parts(Some(content_type)), json),
                Ok(RawBody::Json(_))
            ));
        }
        for content_type in [
            None,
            Some(""),
            Some("text/plain"),
            Some("application/json/x"),
        ] {
            assert_eq!(parse(&parts(content_type), json), Ok(RawBody::NotJson));
        }
        assert_eq!(
            parse(&parts(Some("application/json")), b""),
            Ok(RawBody::Missing)
        );
    }

    #[test]
    fn invalid_json_is_a_422_and_bytes_that_are_not_text_a_400() {
        let json = parts(Some("application/json"));
        assert_eq!(
            parse(&json, b"{nope").unwrap_err().status,
            StatusCode::UNPROCESSABLE_ENTITY
        );
        assert_eq!(
            parse(&json, b"\"\xff\"").unwrap_err().status,
            StatusCode::BAD_REQUEST
        );
    }

    #[test]
    fn encodings_are_detected_like_json_loads() {
        assert_eq!(decode(b"\xef\xbb\xbf{}").as_deref(), Some("{}"));
        assert_eq!(decode(b"{\x00}\x00").as_deref(), Some("{}"));
        assert_eq!(decode(b"\x00{\x00}").as_deref(), Some("{}"));
        assert_eq!(decode(b"\xff\xfe{\x00}\x00").as_deref(), Some("{}"));
        assert_eq!(decode(b"{\x00\x00\x00}\x00\x00\x00").as_deref(), Some("{}"));
        assert_eq!(decode(b"\x00\x00\x00{\x00\x00\x00}").as_deref(), Some("{}"));
    }
}
