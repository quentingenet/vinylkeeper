//! The Discogs references a client sends to add an album or an artist (ExternalReferenceBase of
//! app/schemas/external_reference_schema.py), and the rules of app/utils/discogs_release.py.

use std::sync::LazyLock;

use regex::Regex;

use crate::discogs_markup::pattern;
use crate::text::{is_python_space, python_strip, url_hostname, url_parts};
use crate::unicode::{is_alnum, is_decimal};

/// The only host the image proxy serves
pub const IMAGE_HOST: &str = "i.discogs.com";

/// The only source left: the value the request must give, and the name in external_sources
pub const SOURCE: &str = "discogs";

/// What a reference points to, named as in entity_types
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EntityKind {
    Album,
    Artist,
}

impl EntityKind {
    pub fn parse(name: &str) -> Option<Self> {
        match name {
            "album" => Some(Self::Album),
            "artist" => Some(Self::Artist),
            _ => None,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Album => "album",
            Self::Artist => "artist",
        }
    }
}

/// A reference as the request validators leave it. The title and the cover come from the client:
/// the Discogs enrichment of a new album replaces them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DiscogsReference {
    pub external_id: String,
    pub kind: EntityKind,
    /// Stripped, possibly empty
    pub title: String,
    /// Stripped: empty, or an image of the Discogs CDN
    pub image_url: String,
}

impl DiscogsReference {
    /// The title it is recorded under: an artist loses the disambiguation marks of Discogs
    pub fn clean_title(&self) -> String {
        match self.kind {
            EntityKind::Album => self.title.clone(),
            EntityKind::Artist => clean_artist_name(&self.title),
        }
    }
}

/// A release, master or artist id: `^[0-9]{1,12}$`. It goes into the path of the API calls made
/// with the application's token, so nothing else may reach them.
pub fn is_discogs_id(text: &str) -> bool {
    (1..=12).contains(&text.len()) && text.bytes().all(|b| b.is_ascii_digit())
}

/// An https image of the Discogs CDN
pub fn is_discogs_image(url: &str) -> bool {
    url_parts(url).is_some_and(|(scheme, netloc)| {
        scheme == "https" && url_hostname(&netloc).as_deref() == Some(IMAGE_HOST)
    })
}

/// 'Wings (2)' becomes 'Wings', 'Hirt*' becomes 'Hirt': the disambiguation marks of Discogs
pub fn clean_artist_name(name: &str) -> String {
    let name = python_strip(python_strip(name).trim_end_matches('*'));
    let without_number = strip_disambiguation(name).unwrap_or(name);
    python_strip(without_number.trim_end_matches('*')).to_owned()
}

/// DISAMBIGUATION_SUFFIX.sub("", text) on a label: the final ` (2)` goes. Python's `$` also
/// matches before a final line break, which stays.
pub fn strip_disambiguation_suffix(text: &str) -> String {
    let (body, end) = match text.strip_suffix('\n') {
        Some(body) => (body, "\n"),
        None => (text, ""),
    };
    format!("{}{end}", strip_disambiguation(body).unwrap_or(body))
}

/// SearchService.normalize: lowercased, stripped, without ASCII punctuation, to tell apart the
/// editions of a search page
pub fn search_key_part(text: &str) -> String {
    python_strip(&text.to_lowercase())
        .chars()
        .filter(|c| !c.is_ascii_punctuation())
        .collect()
}

/// SearchService._is_vinyl_format on formats already lowercased: `vinyl`, `lp`, `\d+t` or
/// `\bep\b` in one of them
pub fn is_vinyl_format(formats: &[String]) -> bool {
    let is_word = |c: char| is_alnum(c) || c == '_';
    formats.iter().any(|format| {
        let chars: Vec<char> = format.chars().collect();
        format.contains("vinyl")
            || format.contains("lp")
            || chars
                .windows(2)
                .any(|pair| is_decimal(pair[0]) && pair[1] == 't')
            || chars.windows(2).enumerate().any(|(index, pair)| {
                pair == ['e', 'p']
                    && (index == 0 || !is_word(chars[index - 1]))
                    && chars.get(index + 2).is_none_or(|&next| !is_word(next))
            })
    })
}

static THUMBNAIL_SIZE: LazyLock<Regex> = LazyLock::new(|| pattern(r"/h:\d+/w:\d+/"));

/// SearchService.resize_to_medium: the dimensions of a Discogs thumbnail URL set to 300×300
pub fn resize_to_medium(url: &str) -> String {
    THUMBNAIL_SIZE
        .replace_all(url, "/h:300/w:300/")
        .into_owned()
}

/// The name without its final `\s*\(\d+\)`, when it has one
fn strip_disambiguation(name: &str) -> Option<&str> {
    let (rest, number) = name.strip_suffix(')')?.rsplit_once('(')?;
    if number.is_empty() || !number.chars().all(is_decimal) {
        return None;
    }
    Some(rest.trim_end_matches(is_python_space))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn search_rules_match_python() {
        assert_eq!(
            search_key_part("  Daft Punk - Discovery! "),
            "daft punk  discovery"
        );
        assert_eq!(strip_disambiguation_suffix("Columbia (2)\n"), "Columbia\n");
        assert_eq!(
            strip_disambiguation_suffix("Columbia (2) "),
            "Columbia (2) "
        );
        let formats = |list: &[&str]| list.iter().map(|f| (*f).to_owned()).collect::<Vec<_>>();
        assert!(is_vinyl_format(&formats(&["cd", "12\"", "ep"])));
        assert!(is_vinyl_format(&formats(&["7t"])));
        assert!(!is_vinyl_format(&formats(&["cd", "step", "epic"])));
        assert_eq!(
            resize_to_medium("https://i.discogs.com/a/h:150/w:150/b/h:1/w:2/"),
            "https://i.discogs.com/a/h:300/w:300/b/h:300/w:300/"
        );
    }

    #[test]
    fn only_short_ascii_digits_are_ids() {
        assert!(is_discogs_id("1") && is_discogs_id("123456789012"));
        assert!(!is_discogs_id("") && !is_discogs_id("1234567890123"));
        assert!(!is_discogs_id("12a") && !is_discogs_id("١٢") && !is_discogs_id("12\n"));
    }

    #[test]
    fn only_https_images_of_the_cdn_pass() {
        assert!(is_discogs_image("https://i.discogs.com/a.jpg"));
        assert!(is_discogs_image("HTTPS://user@I.Discogs.com:443/a.jpg"));
        assert!(!is_discogs_image("http://i.discogs.com/a.jpg"));
        assert!(!is_discogs_image("https://i.discogs.com.evil.org/a.jpg"));
        assert!(!is_discogs_image("https://evil.org/@i.discogs.com"));
        assert!(!is_discogs_image("i.discogs.com/a.jpg"));
    }

    #[test]
    fn disambiguation_marks_are_removed() {
        assert_eq!(clean_artist_name("  Wings (2) "), "Wings");
        assert_eq!(clean_artist_name("Hirt*"), "Hirt");
        assert_eq!(clean_artist_name("Hirt* (3)*"), "Hirt");
        assert_eq!(clean_artist_name("Simon & Garfunkel"), "Simon & Garfunkel");
        assert_eq!(clean_artist_name("Prince (Live)"), "Prince (Live)");
        assert_eq!(clean_artist_name("(2)"), "");
    }
}
