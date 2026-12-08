//! The Discogs reference of a request body (ExternalReferenceBase), shared by the routes that add
//! an album or an artist: their own request flattens it.

use serde::Deserialize;
use serde_json::Value;
use vinylkeeper_domain::discogs::{
    DiscogsReference, EntityKind, SOURCE, is_discogs_id, is_discogs_image,
};
use vinylkeeper_domain::text::python_strip;

use crate::fields::field;

/// Every key is required, unknown keys are ignored
#[derive(Deserialize)]
pub struct ReferenceRequest {
    #[serde(deserialize_with = "external_id")]
    external_id: String,
    #[serde(deserialize_with = "entity_type")]
    entity_type: EntityKind,
    #[serde(deserialize_with = "title")]
    title: String,
    #[serde(deserialize_with = "image_url")]
    image_url: String,
    // Checked, then dropped: Discogs is the only source
    #[serde(rename = "source", deserialize_with = "source")]
    _source: (),
}

impl From<ReferenceRequest> for DiscogsReference {
    fn from(request: ReferenceRequest) -> Self {
        Self {
            external_id: request.external_id,
            kind: request.entity_type,
            title: request.title,
            image_url: request.image_url,
        }
    }
}

/// A str field of at most `max` characters, counted before the strip, then stripped
fn bounded(value: Value, max: usize) -> Result<String, &'static str> {
    match value {
        Value::String(text) if text.chars().count() <= max => Ok(python_strip(&text).to_owned()),
        _ => Err("not a string, or too long"),
    }
}

field!(external_id -> String, |value| match value {
    Value::String(id) if is_discogs_id(&id) => Ok(id),
    _ => Err("not a Discogs id"),
});
field!(entity_type -> EntityKind, |value| value
    .as_str()
    .and_then(EntityKind::parse)
    .ok_or("not album or artist"));
field!(title -> String, |value| bounded(value, 512));
field!(image_url -> String, |value| bounded(value, 1024).and_then(|url| {
    if url.is_empty() || is_discogs_image(&url) {
        Ok(url)
    } else {
        Err("not an image of the Discogs CDN")
    }
}));
field!(source -> (), |value| bounded(value, 50).and_then(|source| {
    if source.to_lowercase() == SOURCE {
        Ok(())
    } else {
        Err("source must be discogs")
    }
}));
