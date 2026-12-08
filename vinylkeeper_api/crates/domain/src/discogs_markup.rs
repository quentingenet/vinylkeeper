//! The markup of Discogs free text (an artist's profile) turned into plain text:
//! clean_discogs_markup of app/utils/discogs_release.py, with its patterns. `\s` is written
//! `[\s\x1c-\x1f]`: Python counts those separators as spaces, the regex crate does not.

use std::sync::LazyLock;

use regex::{Captures, Regex};

use crate::discogs::clean_artist_name;
use crate::text::{python_splitlines, python_strip};

/// A pattern written in this crate. A typo in one is a bug the tests catch at the first use,
/// not a failure to report.
#[allow(clippy::expect_used)]
pub(crate) fn pattern(text: &str) -> Regex {
    Regex::new(text).expect("a valid pattern")
}

static LINK: LazyLock<Regex> = LazyLock::new(|| pattern(r"(?is)\[url=[^\]]*\](.*?)\[/url\]"));
static ORPHAN_LINK_TAG: LazyLock<Regex> = LazyLock::new(|| pattern(r"(?i)\[url=[^\]]*\]|\[/url\]"));
static NAMED_REFERENCE: LazyLock<Regex> = LazyLock::new(|| pattern(r"(?i)\[[almrg]=([^\[\]]+)\]"));
static ID_REFERENCE: LazyLock<Regex> = LazyLock::new(|| pattern(r"(?i)\[[almrg]\d+\]"));
static FORMATTING: LazyLock<Regex> = LazyLock::new(|| pattern(r"(?i)\[/?[biu]\]"));
static SPACES: LazyLock<Regex> = LazyLock::new(|| pattern(r"[ \t]+"));
static BLANK_LINES: LazyLock<Regex> = LazyLock::new(|| pattern(r"\n{3,}"));

/// Where a reference by id was: a character no profile contains, so the tidying only touches
/// those places
const REMOVED: &str = "\x00";
static REMOVED_LIST: LazyLock<Regex> =
    LazyLock::new(|| pattern(r"\x00(?:[\s\x1c-\x1f]*(?:,|and|&)[\s\x1c-\x1f]*\x00)+"));
static REMOVED_BEFORE_OTHERS: LazyLock<Regex> =
    LazyLock::new(|| pattern(r"\x00,?[\s\x1c-\x1f]+and others"));
static REMOVED_IN_PARENTHESES: LazyLock<Regex> =
    LazyLock::new(|| pattern(r"[\s\x1c-\x1f]*\([^()\x00]*\x00[^()]*\)"));
/// Python looks ahead at the punctuation; here it is matched and put back
static REMOVED_BEFORE_PUNCTUATION: LazyLock<Regex> =
    LazyLock::new(|| pattern(r"[ \t]*\x00[ \t]*,?([,.;:!?)])"));
static REMOVED_WITH_SPACES: LazyLock<Regex> = LazyLock::new(|| pattern(r"[ \t]*\x00"));

/// '[a=Freeman (3)]' gives 'Freeman', '[url=...]site[/url]' gives 'site', '[i]x[/i]' gives 'x'.
/// A reference by id alone ('[a123456]') has no text to keep: it goes, with what it leaves
/// behind. Line breaks stay, runs of spaces collapse.
pub fn clean_discogs_markup(text: &str) -> String {
    if text.is_empty() {
        return String::new();
    }
    let text = LINK.replace_all(text, "${1}");
    let text = ORPHAN_LINK_TAG.replace_all(&text, "");
    let text =
        NAMED_REFERENCE.replace_all(&text, |captures: &Captures| clean_artist_name(&captures[1]));
    let mut text = FORMATTING.replace_all(&text, "").into_owned();
    if ID_REFERENCE.is_match(&text) {
        text = drop_id_references(&text);
    }
    let lines: Vec<String> = python_splitlines(&text)
        .into_iter()
        .map(|line| python_strip(&SPACES.replace_all(line, " ")).to_owned())
        .collect();
    python_strip(&BLANK_LINES.replace_all(&lines.join("\n"), "\n\n")).to_owned()
}

/// The references by id removed, then the list commas, parentheses and spaces they leave empty
fn drop_id_references(text: &str) -> String {
    let text = ID_REFERENCE.replace_all(text, REMOVED);
    let text = REMOVED_LIST.replace_all(&text, REMOVED);
    let text = REMOVED_BEFORE_OTHERS.replace_all(&text, "others");
    let text = REMOVED_IN_PARENTHESES.replace_all(&text, "");
    let text = REMOVED_BEFORE_PUNCTUATION.replace_all(&text, "${1}");
    REMOVED_WITH_SPACES.replace_all(&text, "").into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    // Answers of clean_discogs_markup to the same profiles
    #[test]
    fn markup_becomes_plain_text_like_python() {
        assert_eq!(
            clean_discogs_markup("Founded by [a=Freeman (3)] in [i]1970[/i]."),
            "Founded by Freeman in 1970."
        );
        assert_eq!(
            clean_discogs_markup("See [url=https://x.org]the site[/url] and [URL=y]"),
            "See the site and"
        );
        assert_eq!(
            clean_discogs_markup("Worked with [a1], [a2] and others"),
            "Worked with others"
        );
        assert_eq!(
            clean_discogs_markup("Member of [a123] (with [a456]), then solo [l7]."),
            "Member of, then solo."
        );
        assert_eq!(
            clean_discogs_markup("  Line one  \r\n\n\n\n\tLine   two  "),
            "Line one\n\nLine two"
        );
        assert_eq!(clean_discogs_markup(""), "");
    }
}
