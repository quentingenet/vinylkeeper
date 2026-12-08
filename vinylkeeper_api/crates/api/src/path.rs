//! Ids in the path, read as Pydantic reads `Path(..., gt=0)` for an int: the text is converted
//! (`" 9 "`, `"+9"`, `"0_9"` and `"9.00"` all give 9), then compared with 0.

use axum::extract::{FromRequestParts, Path};
use axum::http::request::Parts;

use crate::error::ApiError;
use crate::lax::int_text;

/// The id of the only parameter of the route. An id PostgreSQL cannot store in an integer column
/// gives a bare 500, the error asyncpg raises in the Python backend.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PathId(pub i32);

/// The same id, checked only when the handler asks for it. A route with a body validates the
/// body first: FastAPI reports a bad body before it reaches the id.
pub struct LaterPathId(Result<i32, ApiError>);

impl LaterPathId {
    pub fn get(self) -> Result<i32, ApiError> {
        self.0
    }
}

/// The two ids of a route such as /{collection_id}/albums/{album_id}, both valid for Pydantic.
/// Whether they fit the integer columns is checked where Python reaches the database: the
/// second one only after the owner of the collection is checked.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PathPair(pub i64, pub i64);

impl<S: Send + Sync> FromRequestParts<S> for PathPair {
    type Rejection = ApiError;

    async fn from_request_parts(parts: &mut Parts, state: &S) -> Result<Self, ApiError> {
        // A route with another number of parameters (a word after /shared/) refuses the path
        let Ok(Path(texts)) = Path::<Vec<String>>::from_request_parts(parts, state).await else {
            return Err(ApiError::validation());
        };
        match texts.as_slice() {
            [first, second] => match (int_text(first), int_text(second)) {
                (Some(first), Some(second)) if first > 0 && second > 0 => Ok(Self(first, second)),
                _ => Err(ApiError::validation()),
            },
            _ => Err(ApiError::validation()),
        }
    }
}

/// The ids of a route declared with a bare `int`, no bound: 0 and -1 are valid, and simply
/// match nothing. As many as the route has, or a 422 (a word after /shared/ fills fewer).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PathInts<const N: usize>(pub [i64; N]);

impl<S: Send + Sync, const N: usize> FromRequestParts<S> for PathInts<N> {
    type Rejection = ApiError;

    async fn from_request_parts(parts: &mut Parts, state: &S) -> Result<Self, ApiError> {
        let Ok(Path(texts)) = Path::<Vec<String>>::from_request_parts(parts, state).await else {
            return Err(ApiError::validation());
        };
        let ints: Option<Vec<i64>> = texts.iter().map(|text| int_text(text)).collect();
        ints.and_then(|ints| <[i64; N]>::try_from(ints).ok())
            .map(Self)
            .ok_or_else(ApiError::validation)
    }
}

/// An id of the path that the integer columns cannot hold: the bare 500 of asyncpg
pub fn in_table(id: i64) -> Result<i32, ApiError> {
    i32::try_from(id).map_err(|_| {
        ApiError::unhandled(format_args!(
            "invalid input for query argument $1: {id} (value out of int32 range)"
        ))
    })
}

/// What Pydantic makes of the text
#[derive(Debug, PartialEq, Eq)]
enum ParsedId {
    Valid(i32),
    /// A valid int above 0, beyond the integer columns
    OutOfRange,
    Invalid,
}

impl<S: Send + Sync> FromRequestParts<S> for PathId {
    type Rejection = ApiError;

    async fn from_request_parts(parts: &mut Parts, state: &S) -> Result<Self, ApiError> {
        read(parts, state).await.map(Self)
    }
}

impl<S: Send + Sync> FromRequestParts<S> for LaterPathId {
    type Rejection = std::convert::Infallible;

    async fn from_request_parts(
        parts: &mut Parts,
        state: &S,
    ) -> Result<Self, std::convert::Infallible> {
        Ok(Self(read(parts, state).await))
    }
}

async fn read<S: Send + Sync>(parts: &mut Parts, state: &S) -> Result<i32, ApiError> {
    // Percent-decoded text that is not UTF-8 is refused by axum. It could not be an int either.
    // A route without parameter (PATCH on /api/atlas/map) has no text: Pydantic refuses "map".
    let Ok(Path(text)) = Path::<String>::from_request_parts(parts, state).await else {
        return Err(ApiError::validation());
    };
    match parse(&text) {
        ParsedId::Valid(id) => Ok(id),
        ParsedId::Invalid => Err(ApiError::validation()),
        ParsedId::OutOfRange => Err(ApiError::unhandled(format_args!(
            "invalid input for query argument $1: {text} (value out of int32 range)"
        ))),
    }
}

/// `Path(..., gt=0)` of an int: zero or below fails, whatever its size
fn parse(text: &str) -> ParsedId {
    match int_text(text) {
        Some(id) if id > 0 => i32::try_from(id).map_or(ParsedId::OutOfRange, ParsedId::Valid),
        _ => ParsedId::Invalid,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // Answers of pydantic 2 (TypeAdapter(Annotated[int, Field(gt=0)])) to the same texts

    #[test]
    fn converts_like_pydantic() {
        for text in [
            "9",
            " 9 ",
            "+9",
            "09",
            "0_9",
            "9.0",
            "9.00",
            "+9.0",
            "\u{a0}9",
            "\u{2003}9",
            "\t9",
            "9\n",
            "\u{b}9",
        ] {
            assert_eq!(parse(text), ParsedId::Valid(9), "{text:?}");
        }
        assert_eq!(parse("1_000.0"), ParsedId::Valid(1000));
        assert_eq!(parse("2147483647"), ParsedId::Valid(i32::MAX));
    }

    #[test]
    fn refuses_what_pydantic_refuses() {
        for text in [
            "",
            " ",
            "0",
            "00",
            "0.0",
            "-0",
            "+0",
            "-5",
            "5.5",
            "5.",
            "5.0_0",
            "1e3",
            "0x5",
            "5_",
            "_5",
            "5__0",
            "+_5",
            "++5",
            "5 0",
            "\u{663}",
            "\u{ff15}",
            "\u{1c}5",
            "\u{200b}5",
            "abc",
        ] {
            assert_eq!(parse(text), ParsedId::Invalid, "{text:?}");
        }
        assert_eq!(parse(&"1".repeat(4301)), ParsedId::Invalid);
    }

    #[test]
    fn big_ints_are_valid_but_do_not_fit() {
        assert_eq!(parse("2147483648"), ParsedId::OutOfRange);
        assert_eq!(parse(&"9".repeat(30)), ParsedId::OutOfRange);
        assert_eq!(parse(&"1".repeat(4300)), ParsedId::OutOfRange);
        assert_eq!(parse(&format!("-{}", "9".repeat(30))), ParsedId::Invalid);
    }
}
