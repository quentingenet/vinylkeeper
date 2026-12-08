//! Spots of the Vinyl Atlas, as the public sees them.

use time::OffsetDateTime;

use crate::text::{is_http_url, python_repr, python_strip};

#[derive(Debug, Clone, PartialEq)]
pub struct PlaceType {
    pub id: i32,
    pub name: String,
}

/// A marker of the map. Values are shown as stored, untrimmed.
#[derive(Debug, Clone, PartialEq)]
pub struct MapPlace {
    pub id: i32,
    pub latitude: f64,
    pub longitude: f64,
    pub city: String,
    pub country: String,
    pub name: String,
    pub place_type: String,
}

/// A spot as stored. The database already keeps coordinates within their bounds and texts
/// within their lengths.
#[derive(Debug, Clone, PartialEq)]
pub struct Place {
    pub id: i32,
    pub name: String,
    pub address: String,
    pub city: String,
    pub country: String,
    pub latitude: Option<f64>,
    pub longitude: Option<f64>,
    pub description: Option<String>,
    pub source_url: Option<String>,
    pub place_type: PlaceType,
    pub created_at: OffsetDateTime,
    pub updated_at: OffsetDateTime,
}

/// A spot shown to the public, cleaned like the PublicPlaceResponse schema of the Python backend
#[derive(Debug, Clone, PartialEq)]
pub struct PublicPlace {
    pub place: Place,
    pub likes_count: i64,
    pub is_liked: bool,
}

/// Why a stored spot cannot be shown, with the refused value. The Python backend logs it and
/// leaves the spot out.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RejectedPlace {
    BlankText { field: &'static str, value: String },
    InvalidSourceUrl(String),
}

/// Written as Pydantic writes the ValidationError of PublicPlaceResponse
impl std::fmt::Display for RejectedPlace {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let (field, value, kind, message) = match self {
            Self::BlankText { field, value } if value.is_empty() => (
                *field,
                value,
                "string_too_short",
                "String should have at least 1 character",
            ),
            Self::BlankText { field, value } => (
                *field,
                value,
                "value_error",
                if *field == "name" {
                    "Value error, Place name cannot be empty"
                } else {
                    "Value error, Field cannot be empty or whitespace only"
                },
            ),
            Self::InvalidSourceUrl(value) => (
                "source_url",
                value,
                "value_error",
                "Value error, source_url must be a valid HTTP or HTTPS URL",
            ),
        };
        write!(
            f,
            "1 validation error for PublicPlaceResponse\n{field}\n  {message} \
             [type={kind}, input_value={}, input_type=str]\n    \
             For further information visit https://errors.pydantic.dev/2.14/v/{kind}",
            python_repr(value)
        )
    }
}

impl PublicPlace {
    /// Name, address, city and country are trimmed and must not be empty. An empty source URL
    /// becomes None, any other must be an http or https URL and is kept untrimmed.
    pub fn new(mut place: Place, likes_count: i64, is_liked: bool) -> Result<Self, RejectedPlace> {
        place.name = trimmed(&place.name, "name")?;
        place.address = trimmed(&place.address, "address")?;
        place.city = trimmed(&place.city, "city")?;
        place.country = trimmed(&place.country, "country")?;
        place.source_url = match place.source_url {
            Some(url) if python_strip(&url).is_empty() => None,
            Some(url) if is_http_url(&url) => Some(url),
            Some(url) => return Err(RejectedPlace::InvalidSourceUrl(url)),
            None => None,
        };
        Ok(Self {
            place,
            likes_count,
            is_liked,
        })
    }
}

fn trimmed(text: &str, field: &'static str) -> Result<String, RejectedPlace> {
    let stripped = python_strip(text);
    if stripped.is_empty() {
        return Err(RejectedPlace::BlankText {
            field,
            value: text.to_owned(),
        });
    }
    Ok(stripped.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn place() -> Place {
        Place {
            id: 1,
            name: "  Brocante  ".to_owned(),
            address: "Boulevard".to_owned(),
            city: "Paris".to_owned(),
            country: "France".to_owned(),
            latitude: None,
            longitude: None,
            description: None,
            source_url: Some(" ".to_owned()),
            place_type: PlaceType {
                id: 1,
                name: "flea market".to_owned(),
            },
            created_at: OffsetDateTime::UNIX_EPOCH,
            updated_at: OffsetDateTime::UNIX_EPOCH,
        }
    }

    #[test]
    fn texts_are_trimmed_and_a_blank_url_is_dropped() {
        let public = PublicPlace::new(place(), 2, false).unwrap();
        assert_eq!(public.place.name, "Brocante");
        assert_eq!(public.place.source_url, None);
    }

    #[test]
    fn a_valid_url_is_kept_as_stored() {
        let mut place = place();
        place.source_url = Some(" https://example.org".to_owned());
        let public = PublicPlace::new(place, 0, false).unwrap();
        assert_eq!(
            public.place.source_url.as_deref(),
            Some(" https://example.org")
        );
    }

    #[test]
    fn a_spot_python_would_refuse_is_rejected() {
        let mut blank_city = place();
        blank_city.city = " \u{1f}".to_owned();
        assert_eq!(
            PublicPlace::new(blank_city, 0, false),
            Err(RejectedPlace::BlankText {
                field: "city",
                value: " \u{1f}".to_owned()
            })
        );
        let mut bad_url = place();
        bad_url.source_url = Some("not a url".to_owned());
        let refused = PublicPlace::new(bad_url, 0, false).unwrap_err();
        assert_eq!(
            refused.to_string(),
            "1 validation error for PublicPlaceResponse\nsource_url\n  Value error, source_url \
             must be a valid HTTP or HTTPS URL [type=value_error, input_value='not a url', \
             input_type=str]\n    For further information visit \
             https://errors.pydantic.dev/2.14/v/value_error"
        );
    }
}
