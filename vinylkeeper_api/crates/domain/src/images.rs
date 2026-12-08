//! Rules of the cover proxy (app/services/image_proxy_service.py): which sources are fetched,
//! at which sizes and qualities covers are served, and the size Pillow's `thumbnail` gives.

use std::fmt;

use crate::text::{path_without_params, python_strip, split_url};

/// The only host covers are fetched from
pub const ALLOWED_DOMAINS: [&str; 1] = ["i.discogs.com"];
/// The formats Discogs serves, the only ones decoded: names as Pillow writes them
pub const ALLOWED_FORMATS: [&str; 3] = ["JPEG", "PNG", "WEBP"];
/// Largest image fetched, in bytes
pub const MAX_IMAGE_SIZE: usize = 10 * 1024 * 1024;
/// Largest width or height asked
pub const MAX_DIMENSION: i64 = 2048;
pub const DEFAULT_QUALITY: i64 = 85;
/// The sizes and qualities the front end asks for. Any other request is served at the nearest of
/// them: the endpoint is public, so arbitrary values must neither cost a resize each nor multiply
/// the disk cache.
const SERVED_SIZES: [u32; 6] = [128, 200, 220, 240, 300, 500];
const SERVED_QUALITIES: [u8; 3] = [75, 80, 85];

/// WebP when the client accepts it, JPEG otherwise
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CoverFormat {
    Webp,
    Jpeg,
}

impl CoverFormat {
    pub fn for_accept(accept_webp: bool) -> Self {
        if accept_webp { Self::Webp } else { Self::Jpeg }
    }

    /// As written in the cache key and the file extension
    pub fn name(self) -> &'static str {
        match self {
            Self::Webp => "webp",
            Self::Jpeg => "jpeg",
        }
    }

    pub fn content_type(self) -> &'static str {
        match self {
            Self::Webp => "image/webp",
            Self::Jpeg => "image/jpeg",
        }
    }
}

/// Why a source URL is refused, with the message of Python
#[derive(Debug, PartialEq, Eq)]
pub enum SourceRefusal {
    Empty,
    /// No host, or a URL urlparse cannot split
    Malformed,
    /// The host, lowercased
    DomainNotAllowed(String),
    NotHttps,
}

impl fmt::Display for SourceRefusal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Empty => f.write_str("Image URL cannot be empty"),
            Self::Malformed => f.write_str("Invalid image URL format"),
            Self::DomainNotAllowed(domain) => write!(f, "Domain not allowed: {domain}"),
            Self::NotHttps => f.write_str("Image URL must use https"),
        }
    }
}

/// The URL of a Discogs image reduced to https, its host and its path: what is fetched and what
/// the cache key holds. A query (`?x=1`) would make a new fetch and a new cache file each time;
/// a user, a password or a port make the host differ, so they are refused.
pub fn normalize_source(url: &str) -> Result<String, SourceRefusal> {
    if python_strip(url).is_empty() {
        return Err(SourceRefusal::Empty);
    }
    // urlparse raises on unbalanced brackets: Python answers a bare 500 there
    let split = split_url(url).ok_or(SourceRefusal::Malformed)?;
    let domain = split.netloc.unwrap_or_default().to_lowercase();
    if domain.is_empty() {
        return Err(SourceRefusal::Malformed);
    }
    if !ALLOWED_DOMAINS.contains(&domain.as_str()) {
        return Err(SourceRefusal::DomainNotAllowed(domain));
    }
    if split.scheme.as_deref() != Some("https") {
        return Err(SourceRefusal::NotHttps);
    }
    Ok(format!(
        "https://{domain}{}",
        path_without_params(&split.path)
    ))
}

/// Width and height asked, each up to MAX_DIMENSION
#[derive(Debug, PartialEq, Eq)]
pub enum DimensionRefusal {
    NotPositive,
    TooLarge,
}

impl fmt::Display for DimensionRefusal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotPositive => f.write_str("Width and height must be positive integers"),
            Self::TooLarge => write!(
                f,
                "Dimensions exceed maximum allowed size ({MAX_DIMENSION})"
            ),
        }
    }
}

pub fn check_dimensions(width: i64, height: i64) -> Result<(), DimensionRefusal> {
    if width <= 0 || height <= 0 {
        return Err(DimensionRefusal::NotPositive);
    }
    if width > MAX_DIMENSION || height > MAX_DIMENSION {
        return Err(DimensionRefusal::TooLarge);
    }
    Ok(())
}

/// The smallest served size at least as large as asked, the largest beyond it
pub fn snap_size(value: i64) -> u32 {
    SERVED_SIZES
        .into_iter()
        .find(|size| i64::from(*size) >= value)
        .unwrap_or(SERVED_SIZES[SERVED_SIZES.len() - 1])
}

/// The nearest served quality, the lower one on a tie
pub fn snap_quality(quality: i64) -> u8 {
    SERVED_QUALITIES
        .into_iter()
        .min_by_key(|served| ((i64::from(*served) - quality).abs(), *served))
        .unwrap_or(SERVED_QUALITIES[SERVED_QUALITIES.len() - 1])
}

/// The size Pillow's `Image.thumbnail` resizes to: the aspect ratio kept within the box, never
/// larger than the image. None when the image is left as it is.
pub fn thumbnail_size(
    width: u32,
    height: u32,
    box_width: u32,
    box_height: u32,
) -> Option<(u32, u32)> {
    if width == 0 || height == 0 || (box_width >= width && box_height >= height) {
        return None;
    }
    let aspect = f64::from(width) / f64::from(height);
    let (x, y) = (f64::from(box_width), f64::from(box_height));
    let size = if x / y >= aspect {
        let scaled = round_aspect(y * aspect, |n| (aspect - n / y).abs());
        (scaled, box_height)
    } else {
        let scaled = round_aspect(x / aspect, |n| {
            if n == 0.0 {
                0.0
            } else {
                (aspect - x / n).abs()
            }
        });
        (box_width, scaled)
    };
    (size != (width, height)).then_some(size)
}

/// Floor or ceiling, whichever keeps the aspect ratio best (the floor on a tie, as `min` keeps
/// the first), at least 1
fn round_aspect(number: f64, key: impl Fn(f64) -> f64) -> u32 {
    let (floor, ceil) = (number.floor(), number.ceil());
    let best = if key(ceil) < key(floor) { ceil } else { floor };
    // `as` saturates; the value is at most the box size here
    (best as u32).max(1)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sources_are_reduced_to_https_host_and_path() {
        assert_eq!(
            normalize_source("https://I.Discogs.com/a/b.jpg?x=1#f").unwrap(),
            "https://i.discogs.com/a/b.jpg"
        );
        assert_eq!(
            normalize_source(" \thttps://i.discogs.com/a;p/b.jpg;q=1").unwrap(),
            "https://i.discogs.com/a;p/b.jpg"
        );
        assert_eq!(normalize_source("  "), Err(SourceRefusal::Empty));
        assert_eq!(
            normalize_source("i.discogs.com/a.jpg"),
            Err(SourceRefusal::Malformed)
        );
        assert_eq!(
            normalize_source("https://[i.discogs.com/a"),
            Err(SourceRefusal::Malformed)
        );
        assert_eq!(
            normalize_source("https://i.discogs.com:443/a.jpg"),
            Err(SourceRefusal::DomainNotAllowed(
                "i.discogs.com:443".to_owned()
            ))
        );
        assert_eq!(
            normalize_source("http://i.discogs.com/a.jpg"),
            Err(SourceRefusal::NotHttps)
        );
        assert_eq!(
            SourceRefusal::DomainNotAllowed("x.org".to_owned()).to_string(),
            "Domain not allowed: x.org"
        );
    }

    #[test]
    fn dimensions_are_bounded() {
        assert_eq!(check_dimensions(2048, 1), Ok(()));
        assert_eq!(check_dimensions(2049, 1), Err(DimensionRefusal::TooLarge));
        assert_eq!(check_dimensions(0, 1), Err(DimensionRefusal::NotPositive));
    }

    #[test]
    fn requests_snap_to_the_served_values() {
        assert_eq!(snap_size(1), 128);
        assert_eq!(snap_size(201), 220);
        assert_eq!(snap_size(300), 300);
        assert_eq!(snap_size(2048), 500);
        assert_eq!(snap_quality(1), 75);
        assert_eq!(snap_quality(77), 75);
        assert_eq!(snap_quality(78), 80);
        assert_eq!(snap_quality(83), 85);
        assert_eq!(snap_quality(100), 85);
    }

    /// Values of Pillow 13 (Image.new(...).thumbnail(box).size)
    #[test]
    fn thumbnails_keep_the_aspect_ratio_like_pillow() {
        assert_eq!(thumbnail_size(600, 600, 300, 300), Some((300, 300)));
        assert_eq!(thumbnail_size(600, 590, 128, 128), Some((128, 126)));
        assert_eq!(thumbnail_size(597, 600, 220, 220), Some((219, 220)));
        assert_eq!(thumbnail_size(1000, 3, 128, 128), Some((128, 1)));
        assert_eq!(thumbnail_size(200, 200, 300, 300), None);
        assert_eq!(thumbnail_size(400, 200, 500, 128), Some((256, 128)));
    }
}
