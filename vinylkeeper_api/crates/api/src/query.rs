//! Query parameters read as Starlette reads them: percent and `+` decoded, invalid UTF-8
//! replaced. A single parameter takes the last value of a repeated name, a list takes them all.

use std::collections::HashMap;

use axum::extract::FromRequestParts;
use axum::http::request::Parts;

use crate::error::ApiError;

pub struct QueryParams(HashMap<String, Vec<String>>);

impl QueryParams {
    pub fn parse(query: Option<&str>) -> Self {
        let mut params: HashMap<String, Vec<String>> = HashMap::new();
        for (name, value) in form_urlencoded::parse(query.unwrap_or_default().as_bytes()) {
            params
                .entry(name.into_owned())
                .or_default()
                .push(value.into_owned());
        }
        Self(params)
    }

    /// The value as sent, if sent
    pub fn text(&self, name: &str) -> Option<&str> {
        self.0
            .get(name)
            .and_then(|values| values.last())
            .map(String::as_str)
    }

    /// Every value of a `list[str]` parameter, in order, none when absent
    pub fn texts(&self, name: &str) -> Vec<String> {
        self.0.get(name).cloned().unwrap_or_default()
    }

    /// Every value of a `list[int]` parameter, each read like Pydantic reads a text
    pub fn ints(&self, name: &str) -> Result<Vec<i64>, ApiError> {
        self.texts(name)
            .iter()
            .map(|text| crate::lax::int_text(text).ok_or_else(ApiError::validation))
            .collect()
    }

    /// A `bool` parameter read like Pydantic reads a text (true, 1, yes, on... in any case),
    /// the default when absent
    pub fn flag(&self, name: &str, default: bool) -> Result<bool, ApiError> {
        match self.text(name) {
            None => Ok(default),
            Some(text) => crate::lax::bool_value(&serde_json::Value::String(text.to_owned()))
                .ok_or_else(ApiError::validation),
        }
    }

    /// A required text of at least one character (`Query(..., min_length=1)`)
    pub fn required_text(&self, name: &str) -> Result<&str, ApiError> {
        match self.text(name) {
            Some(value) if !value.is_empty() => Ok(value),
            _ => Err(ApiError::validation()),
        }
    }
}

impl QueryParams {
    /// An int parameter (`Query(default, gt=..., le=...)`), read like Pydantic reads a text,
    /// within the given bounds
    pub fn int_within(
        &self,
        name: &str,
        default: i64,
        bounds: std::ops::RangeInclusive<i64>,
    ) -> Result<i64, ApiError> {
        Ok(self.optional_int(name, bounds)?.unwrap_or(default))
    }

    /// An `Optional[int]` parameter within the given bounds, None when absent
    pub fn optional_int(
        &self,
        name: &str,
        bounds: std::ops::RangeInclusive<i64>,
    ) -> Result<Option<i64>, ApiError> {
        let Some(text) = self.text(name) else {
            return Ok(None);
        };
        match crate::lax::int_text(text) {
            Some(value) if bounds.contains(&value) => Ok(Some(value)),
            _ => Err(ApiError::validation()),
        }
    }
}

impl<S: Send + Sync> FromRequestParts<S> for QueryParams {
    type Rejection = ApiError;

    async fn from_request_parts(parts: &mut Parts, _: &S) -> Result<Self, Self::Rejection> {
        Ok(Self::parse(parts.uri.query()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decodes_like_starlette() {
        let params =
            QueryParams::parse(Some("city=Saint+Denis&country=Fran%C3%A7e&city=Lyon&x=%FF"));
        assert_eq!(params.required_text("city").unwrap(), "Lyon");
        assert_eq!(params.required_text("country").unwrap(), "Françe");
        assert_eq!(params.required_text("x").unwrap(), "\u{FFFD}");
    }

    #[test]
    fn a_list_takes_every_value() {
        let params = QueryParams::parse(Some("eras=1970&eras=+1980&moods=dark&eras=1990"));
        assert_eq!(params.ints("eras").unwrap(), [1970, 1980, 1990]);
        assert!(params.ints("genres").unwrap().is_empty());
        assert!(QueryParams::parse(Some("eras=x")).ints("eras").is_err());
    }

    #[test]
    fn a_flag_reads_the_words_of_pydantic() {
        let params = QueryParams::parse(Some("a=true&b=0&c=YES&d=maybe&e="));
        assert!(params.flag("a", false).unwrap());
        assert!(!params.flag("b", true).unwrap());
        assert!(params.flag("c", false).unwrap());
        assert!(params.flag("d", false).is_err());
        assert!(params.flag("e", false).is_err());
        assert!(params.flag("absent", true).unwrap());
    }

    #[test]
    fn missing_and_empty_values_are_refused() {
        let params = QueryParams::parse(Some("city=&country=%20"));
        assert!(params.required_text("city").is_err());
        assert!(params.required_text("nope").is_err());
        assert_eq!(params.required_text("country").unwrap(), " ");
    }
}
