//! Coordinates of a city from Nominatim, the geocoder of OpenStreetMap (app/utils/geocoding.py).
//! Its usage policy asks for a User-Agent that names the application.

use std::time::Duration;

use reqwest::redirect::Policy;
use serde_json::Value;
use vinylkeeper_application::spots::Geocoder;
use vinylkeeper_domain::text::{float_literal, python_repr, python_strip};

/// The address Python has in its code, used when NOMINATIM_URL is not set
pub const DEFAULT_NOMINATIM_URL: &str = "https://nominatim.openstreetmap.org/search";

const TIMEOUT: Duration = Duration::from_secs(15);

#[derive(Clone)]
pub struct NominatimGeocoder {
    client: reqwest::Client,
    url: String,
}

#[derive(Debug, thiserror::Error)]
#[error("cannot build the HTTP client of the geocoder: {0}")]
pub struct GeocoderError(#[from] reqwest::Error);

impl NominatimGeocoder {
    /// Opens no connection. Redirects are not followed, as httpx does by default: a redirect
    /// counts as a failure. Nominatim asks every client to name itself in its User-Agent.
    pub fn new(url: &str, user_agent: &str) -> Result<Self, GeocoderError> {
        let client = reqwest::Client::builder()
            .timeout(TIMEOUT)
            .redirect(Policy::none())
            .user_agent(user_agent)
            .build()?;
        Ok(Self {
            client,
            url: url.to_owned(),
        })
    }

    async fn search(&self, query: &str) -> Result<Vec<u8>, Failure> {
        // The parameters of geocoding.py, in its order
        let params: String = form_urlencoded::Serializer::new(String::new())
            .append_pair("q", query)
            .append_pair("format", "json")
            .append_pair("limit", "1")
            .append_pair("addressdetails", "1")
            .append_pair("countrycodes", "")
            .append_pair("accept-language", "en")
            .finish();
        let response = self
            .client
            .get(format!("{}?{params}", self.url))
            .send()
            .await
            .map_err(Failure::Network)?;
        if !response.status().is_success() {
            return Err(Failure::Status(crate::http_status::status_error(&response)));
        }
        let body = response.bytes().await.map_err(Failure::Network)?;
        Ok(body.to_vec())
    }
}

/// A request that brought no answer to read
enum Failure {
    /// Any answer outside 2xx, redirects included, as httpx's raise_for_status refuses it
    Status(String),
    Network(reqwest::Error),
}

/// Why no coordinates came out of an answer, each logged as geocoding.py logs it
#[derive(Debug, Clone, PartialEq)]
enum Miss {
    /// An empty answer
    NoResults,
    /// Coordinates out of bounds, NaN included
    Invalid(f64, f64),
    /// The ValueError, KeyError or TypeError Python catches as a parsing error
    Parsing(String),
    /// Any other exception, such as an AttributeError on a result that is not an object
    Unexpected(String),
}

impl Geocoder for NominatimGeocoder {
    async fn locate(&self, city: &str, country: &str) -> Option<(f64, f64)> {
        let query = format!("{}, {}", python_strip(city), python_strip(country));
        let body = match self.search(&query).await {
            Ok(body) => body,
            Err(Failure::Status(error)) => {
                tracing::error!("HTTP error during geocoding for {city}, {country}: {error}");
                return None;
            }
            Err(Failure::Network(error)) => {
                tracing::error!("Network error during geocoding for {city}, {country}: {error}");
                return None;
            }
        };
        let outcome = serde_json::from_slice::<Value>(&body)
            .map_err(|error| Miss::Parsing(error.to_string()))
            .and_then(|data| first_coordinates(&data));
        match outcome {
            Ok(coordinates) => return Some(coordinates),
            Err(Miss::NoResults) => tracing::warn!("No geocoding results found for {query}"),
            Err(Miss::Invalid(latitude, longitude)) => tracing::warn!(
                "Invalid coordinates returned for {query}: ({latitude:?}, {longitude:?})"
            ),
            Err(Miss::Parsing(error)) => tracing::error!(
                "Data parsing error during geocoding for {city}, {country}: {error}"
            ),
            Err(Miss::Unexpected(error)) => {
                tracing::error!("Unexpected error during geocoding for {city}, {country}: {error}")
            }
        }
        None
    }
}

/// `data[0]["lat"]` and `["lon"]` read like geocoding.py: `if data and len(data) > 0`, a missing
/// key counts as 0, a value is converted by `float()`, coordinates out of bounds are refused
fn first_coordinates(data: &Value) -> Result<(f64, f64), Miss> {
    let first = match data {
        Value::Null | Value::Bool(false) => return Err(Miss::NoResults),
        Value::Array(items) if items.is_empty() => return Err(Miss::NoResults),
        Value::Object(map) if map.is_empty() => return Err(Miss::NoResults),
        Value::String(text) if text.is_empty() => return Err(Miss::NoResults),
        Value::Number(number) if number.as_f64() == Some(0.0) => return Err(Miss::NoResults),
        Value::Array(items) => &items[0],
        // data[0] on a dict
        Value::Object(_) => return Err(Miss::Parsing("0".to_owned())),
        // data[0] on a str is its first character, which has no .get
        Value::String(_) => return Err(no_get("str")),
        Value::Bool(true) | Value::Number(_) => {
            return Err(Miss::Parsing(format!(
                "object of type '{}' has no len()",
                type_name(data)
            )));
        }
    };
    let Value::Object(result) = first else {
        return Err(no_get(type_name(first)));
    };
    let latitude = result.get("lat").map_or(Ok(0.0), python_float)?;
    let longitude = result.get("lon").map_or(Ok(0.0), python_float)?;
    if (-90.0..=90.0).contains(&latitude) && (-180.0..=180.0).contains(&longitude) {
        Ok((latitude, longitude))
    } else {
        Err(Miss::Invalid(latitude, longitude))
    }
}

fn no_get(type_name: &str) -> Miss {
    Miss::Unexpected(format!("'{type_name}' object has no attribute 'get'"))
}

/// The name Python gives to the type of a JSON value
fn type_name(value: &Value) -> &'static str {
    match value {
        Value::Null => "NoneType",
        Value::Bool(_) => "bool",
        Value::Number(number) if number.is_f64() => "float",
        Value::Number(_) => "int",
        Value::String(_) => "str",
        Value::Array(_) => "list",
        Value::Object(_) => "dict",
    }
}

/// Python's `float(value)` for a JSON value, with the message of its ValueError or TypeError
fn python_float(value: &Value) -> Result<f64, Miss> {
    match value {
        Value::Number(number) => number
            .as_f64()
            .ok_or_else(|| Miss::Parsing("int too large to convert to float".to_owned())),
        Value::Bool(flag) => Ok(f64::from(u8::from(*flag))),
        Value::String(text) => float_literal(python_strip(text)).ok_or_else(|| {
            Miss::Parsing(format!(
                "could not convert string to float: {}",
                python_repr(text)
            ))
        }),
        Value::Null | Value::Array(_) | Value::Object(_) => Err(Miss::Parsing(format!(
            "float() argument must be a string or a real number, not '{}'",
            type_name(value)
        ))),
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    // The answers of geocoding.py to the same bodies

    #[test]
    fn reads_the_first_result_like_python() {
        let read = |value: Value| first_coordinates(&value);
        assert_eq!(
            read(json!([{"lat": "48.8588897", "lon": "2.3200410"}])),
            Ok((48.858_889_7, 2.320_041))
        );
        assert_eq!(
            read(json!([{"lat": 12.5, "lon": -7.25}])),
            Ok((12.5, -7.25))
        );
        assert_eq!(
            read(json!([{"lat": " 1_0.5 ", "lon": "+2."}])),
            Ok((10.5, 2.0))
        );
        assert_eq!(read(json!([{"lat": true, "lon": false}])), Ok((1.0, 0.0)));
        assert_eq!(read(json!([{}])), Ok((0.0, 0.0)));
    }

    #[test]
    fn each_miss_is_the_one_python_logs() {
        let read = |value: Value| first_coordinates(&value);
        assert_eq!(read(json!([])), Err(Miss::NoResults));
        assert_eq!(read(Value::Null), Err(Miss::NoResults));
        assert_eq!(
            read(json!({"lat": "1"})),
            Err(Miss::Parsing("0".to_owned()))
        );
        assert_eq!(read(json!([["1", "1"]])), Err(no_get("list")));
        assert_eq!(
            read(json!([{"lat": "123.0", "lon": "0"}])),
            Err(Miss::Invalid(123.0, 0.0))
        );
        assert!(matches!(
            read(json!([{"lat": "nan", "lon": "0"}])),
            Err(Miss::Invalid(latitude, _)) if latitude.is_nan()
        ));
        assert_eq!(
            read(json!([{"lat": "north", "lon": "0"}])),
            Err(Miss::Parsing(
                "could not convert string to float: 'north'".to_owned()
            ))
        );
        assert_eq!(
            read(json!([{"lat": null, "lon": "0"}])),
            Err(Miss::Parsing(
                "float() argument must be a string or a real number, not 'NoneType'".to_owned()
            ))
        );
        assert_eq!(
            read(json!(3)),
            Err(Miss::Parsing(
                "object of type 'int' has no len()".to_owned()
            ))
        );
    }
}
