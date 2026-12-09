//! Text rules that must behave like their Python counterparts.

use time::OffsetDateTime;

/// Python's `str.isspace`. Rust's `char::is_whitespace` leaves out the separators U+001C to
/// U+001F, which Python counts as spaces.
pub fn is_python_space(c: char) -> bool {
    c.is_whitespace() || ('\u{1c}'..='\u{1f}').contains(&c)
}

/// Every email address of a text as john.doe@***: the part before the @ stays whole and the
/// domain is masked. Letters and digits of every script count, so an address with accents is
/// masked too. Usernames never hold an @, so they are left whole.
pub fn mask_email(text: &str) -> String {
    let is_local = |c: char| c.is_alphanumeric() || "._%+-".contains(c);
    let is_domain = |c: char| c.is_alphanumeric() || ".-".contains(c);
    let chars: Vec<char> = text.chars().collect();
    let mut masked: Vec<char> = Vec::with_capacity(chars.len());
    let mut index = 0;
    while index < chars.len() {
        if chars[index] == '@' {
            let local = masked.iter().rev().take_while(|&&c| is_local(c)).count();
            let domain = chars[index + 1..]
                .iter()
                .take_while(|&&c| is_domain(c))
                .count();
            if local > 0 && domain > 0 {
                masked.extend("@***".chars());
                index += 1 + domain;
                continue;
            }
        }
        masked.push(chars[index]);
        index += 1;
    }
    masked.into_iter().collect()
}

/// Python's `repr()` of a str, as `!r` writes it in a log line: single quotes, unless the text
/// has some and no double quote
pub fn python_repr(text: &str) -> String {
    let mut out = String::with_capacity(text.len() + 2);
    let quote = if text.contains('\'') && !text.contains('"') {
        '"'
    } else {
        '\''
    };
    out.push(quote);
    for c in text.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if c == quote => {
                out.push('\\');
                out.push(c);
            }
            c if (c as u32) < 0x20 || c as u32 == 0x7f => {
                out.push_str(&format!("\\x{:02x}", c as u32));
            }
            c => out.push(c),
        }
    }
    out.push(quote);
    out
}

/// Python's `str.strip()` without argument
/// datetime.isoformat() of a UTC timestamp as asyncpg returns it: microseconds only when there
/// are some
pub fn python_isoformat(value: &OffsetDateTime) -> String {
    python_datetime(value, 'T')
}

/// str(datetime): isoformat with a space between the date and the time
pub fn python_str_datetime(value: &OffsetDateTime) -> String {
    python_datetime(value, ' ')
}

fn python_datetime(value: &OffsetDateTime, separator: char) -> String {
    let value = value.to_offset(time::UtcOffset::UTC);
    let (year, month, day) = (value.year(), u8::from(value.month()), value.day());
    let (hour, minute, second, micros) = value.to_hms_micro();
    let base = format!("{year:04}-{month:02}-{day:02}{separator}{hour:02}:{minute:02}:{second:02}");
    if micros == 0 {
        format!("{base}+00:00")
    } else {
        format!("{base}.{micros:06}+00:00")
    }
}

pub fn python_strip(text: &str) -> &str {
    text.trim_matches(is_python_space)
}

/// The check of the `source_url` validators: `urlparse(url)` gives an http or https scheme and a
/// non-empty netloc
pub fn is_http_url(url: &str) -> bool {
    url_parts(url).is_some_and(|(scheme, netloc)| {
        matches!(scheme.as_str(), "http" | "https") && !netloc.is_empty()
    })
}

/// The scheme, lowercased, and the netloc of `urllib.parse.urlsplit` of Python 3.12, for what
/// matters here. None without a scheme or without `//`, and where urlsplit raises ValueError
/// (unbalanced brackets), which a validator turns into a refusal.
pub fn url_parts(url: &str) -> Option<(String, String)> {
    let split = split_url(url)?;
    Some((split.scheme?, split.netloc?))
}

/// The netloc of `urlsplit`, with or without a scheme (`//host/path` has one too)
pub fn url_netloc(url: &str) -> Option<String> {
    split_url(url)?.netloc
}

/// What `urlsplit` gives, for the parts read here
#[derive(Debug, PartialEq, Eq)]
pub struct SplitUrl {
    /// Lowercased, None when absent
    pub scheme: Option<String>,
    /// None without `//`
    pub netloc: Option<String>,
    /// Up to the query or the fragment
    pub path: String,
}

/// `urlsplit` of Python 3.12. None where it raises ValueError (unbalanced brackets).
pub fn split_url(url: &str) -> Option<SplitUrl> {
    // urlsplit strips leading C0 controls and spaces, and removes tabs and newlines anywhere
    let cleaned: String = url
        .trim_start_matches(|c: char| c <= ' ')
        .chars()
        .filter(|c| !matches!(c, '\t' | '\r' | '\n'))
        .collect();
    let (scheme, rest) = match cleaned.split_once(':') {
        Some((scheme, rest)) if is_scheme(scheme) => {
            (Some(scheme.to_ascii_lowercase()), rest.to_owned())
        }
        _ => (None, cleaned),
    };
    let (netloc, after_netloc) = match rest.strip_prefix("//") {
        Some(after) => {
            let end = after.find(['/', '?', '#']).unwrap_or(after.len());
            let netloc = &after[..end];
            if netloc.contains('[') != netloc.contains(']') {
                return None;
            }
            (Some(netloc.to_owned()), &after[end..])
        }
        None => (None, rest.as_str()),
    };
    let path = after_netloc
        .split(['?', '#'])
        .next()
        .unwrap_or_default()
        .to_owned();
    Some(SplitUrl {
        scheme,
        netloc,
        path,
    })
}

/// The path of `urlparse`, which also cuts the parameters (`;...`) of the last segment
pub fn path_without_params(path: &str) -> &str {
    let last_segment = path.rfind('/').unwrap_or(0);
    match path[last_segment..].find(';') {
        Some(semicolon) => &path[..last_segment + semicolon],
        None => path,
    }
}

fn is_scheme(text: &str) -> bool {
    text.chars().next().is_some_and(|c| c.is_ascii_alphabetic())
        && text
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '-' | '.'))
}

/// The `hostname` of a parsed URL: no user, no port, lowercased, None when empty
pub fn url_hostname(netloc: &str) -> Option<String> {
    let host_and_port = netloc.rsplit_once('@').map_or(netloc, |(_, host)| host);
    let host = match host_and_port.split_once('[') {
        Some((_, bracketed)) => bracketed.split(']').next().unwrap_or_default(),
        None => host_and_port.split(':').next().unwrap_or_default(),
    };
    (!host.is_empty()).then(|| host.to_lowercase())
}

/// A float written as text, already trimmed, as Python's `float()` and Pydantic read it: digits
/// may be grouped with single underscores (PEP 515), and `inf` or `nan` are accepted in any case
pub fn float_literal(text: &str) -> Option<f64> {
    let bytes = text.as_bytes();
    let grouped_well = bytes.iter().enumerate().all(|(i, b)| {
        *b != b'_'
            || (i > 0
                && bytes[i - 1].is_ascii_digit()
                && bytes.get(i + 1).is_some_and(u8::is_ascii_digit))
    });
    if !grouped_well {
        return None;
    }
    text.replace('_', "").parse().ok()
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_datetime_is_written_as_python_writes_it() {
        let at = time::macros::datetime!(2026-01-03 08:00:00 UTC);
        assert_eq!(python_isoformat(&at), "2026-01-03T08:00:00+00:00");
        let later = at + time::Duration::milliseconds(500);
        assert_eq!(
            python_str_datetime(&later),
            "2026-01-03 08:00:00.500000+00:00"
        );
    }

    use super::*;

    #[test]
    fn emails_keep_the_part_before_the_at_sign_only() {
        assert_eq!(
            mask_email("Email already exists: john.doe@example.org"),
            "Email already exists: john.doe@***"
        );
        assert_eq!(
            mask_email("from a@b.org to zoé.martin@exemple.fr, then"),
            "from a@*** to zoé.martin@***, then"
        );
        assert_eq!(mask_email("éloïse@exemple.fr"), "éloïse@***");
        assert_eq!(mask_email("a@b@c"), "a@***@c");
        assert_eq!(mask_email("no @ here, x@ and @y"), "no @ here, x@ and @y");
        assert_eq!(mask_email("by dj_kent.42"), "by dj_kent.42");
    }

    #[test]
    fn strip_removes_the_separators_python_counts_as_spaces() {
        assert_eq!(python_strip("\u{1c} name \u{a0}\n"), "name");
        assert_eq!(python_strip("\u{200b}name"), "\u{200b}name");
    }

    #[test]
    fn http_urls_match_python() {
        // Expected values from Python's urlparse
        for url in [
            "https://example.org",
            "http://example.org/a?b#c",
            "HTTPS://example.org",
            " https://example.org",
            "https://ex\nample.org",
            "http://[::1]/",
        ] {
            assert!(is_http_url(url), "{url}");
        }
        for url in [
            "not a url",
            "ftp://example.org",
            "https://",
            "https:/example.org",
            "example.org",
            "https://[::1/",
            "1http://example.org",
        ] {
            assert!(!is_http_url(url), "{url}");
        }
    }

    #[test]
    fn floats_are_read_like_python() {
        assert_eq!(float_literal("1_0.5"), Some(10.5));
        assert_eq!(float_literal("+2."), Some(2.0));
        assert_eq!(float_literal(".5"), Some(0.5));
        assert_eq!(float_literal("1e1"), Some(10.0));
        assert_eq!(float_literal("-Infinity"), Some(f64::NEG_INFINITY));
        assert!(float_literal("NaN").is_some_and(f64::is_nan));
        for text in ["", "_1", "1_", "1__0", "1_.5", "0x10", "north", " 1"] {
            assert_eq!(float_literal(text), None, "{text:?}");
        }
    }
}

/// Python's `repr()` of a float: the shortest text that reads back the same, in exponent form
/// below 1e-4 and from 1e16 on
pub fn python_float_repr(value: f64) -> String {
    if value.is_nan() {
        return "nan".to_owned();
    }
    if value.is_infinite() {
        return if value > 0.0 { "inf" } else { "-inf" }.to_owned();
    }
    let scientific = format!("{value:e}");
    let (mantissa, exponent) = scientific.split_once('e').unwrap_or((&scientific, "0"));
    let exponent: i32 = exponent.parse().unwrap_or(0);
    if (-4..16).contains(&exponent) {
        let fixed = format!("{value}");
        if fixed.contains('.') {
            fixed
        } else {
            format!("{fixed}.0")
        }
    } else {
        let sign = if exponent < 0 { '-' } else { '+' };
        format!("{mantissa}e{sign}{:02}", exponent.abs())
    }
}

/// `urllib.parse.quote_plus`: letters, digits and `_.-~` kept, a space as `+`, any other byte of
/// the UTF-8 text as %XX
pub fn quote_plus(text: &str) -> String {
    percent_encode(text, true)
}

/// `urllib.parse.quote(text, safe="")`: as quote_plus, a space as %20
pub fn quote(text: &str) -> String {
    percent_encode(text, false)
}

fn percent_encode(text: &str, space_as_plus: bool) -> String {
    let mut out = String::with_capacity(text.len());
    for byte in text.bytes() {
        match byte {
            b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' | b'_' | b'.' | b'-' | b'~' => {
                out.push(char::from(byte));
            }
            b' ' if space_as_plus => out.push('+'),
            _ => out.push_str(&format!("%{byte:02X}")),
        }
    }
    out
}

/// `urllib.parse.parse_qsl` of a query, split on `&` only, blank values and pairs without `=`
/// left out as by default: `+` and %XX
/// decoded, invalid UTF-8 replaced
pub fn parse_qsl(query: &str) -> Vec<(String, String)> {
    query
        .split('&')
        .filter(|pair| !pair.is_empty())
        .filter_map(|pair| {
            let (name, value) = pair.split_once('=')?;
            (!value.is_empty()).then(|| (unquote_plus(name), unquote_plus(value)))
        })
        .collect()
}

/// `urllib.parse.unquote_plus`
fn unquote_plus(text: &str) -> String {
    let bytes = text.replace('+', " ").into_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        let hex = bytes
            .get(i + 1..i + 3)
            .and_then(|pair| std::str::from_utf8(pair).ok())
            .filter(|pair| pair.bytes().all(|b| b.is_ascii_hexdigit()))
            .and_then(|pair| u8::from_str_radix(pair, 16).ok());
        match (bytes[i], hex) {
            (b'%', Some(byte)) => {
                out.push(byte);
                i += 3;
            }
            (byte, _) => {
                out.push(byte);
                i += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// `str.splitlines()`: every line break of Python (\r\n counting as one), no empty line after
/// the last break
pub fn python_splitlines(text: &str) -> Vec<&str> {
    let is_break = |c: char| {
        matches!(
            c,
            '\n' | '\r'
                | '\u{b}'
                | '\u{c}'
                | '\u{1c}'
                | '\u{1d}'
                | '\u{1e}'
                | '\u{85}'
                | '\u{2028}'
                | '\u{2029}'
        )
    };
    let mut lines = Vec::new();
    let mut start = 0;
    let mut chars = text.char_indices().peekable();
    while let Some((index, c)) = chars.next() {
        if is_break(c) {
            lines.push(&text[start..index]);
            let mut end = index + c.len_utf8();
            if c == '\r' && chars.peek().is_some_and(|&(_, next)| next == '\n') {
                chars.next();
                end += 1;
            }
            start = end;
        }
    }
    if start < text.len() {
        lines.push(&text[start..]);
    }
    lines
}

#[cfg(test)]
mod python_tests {
    use super::*;

    #[test]
    fn floats_read_like_python_repr() {
        assert_eq!(python_float_repr(1972.0), "1972.0");
        assert_eq!(python_float_repr(0.1), "0.1");
        assert_eq!(python_float_repr(1e16), "1e+16");
        assert_eq!(python_float_repr(1.5e-7), "1.5e-07");
        assert_eq!(python_float_repr(0.0001), "0.0001");
        assert_eq!(python_float_repr(-2.5), "-2.5");
    }

    #[test]
    fn queries_are_quoted_like_quote_plus() {
        assert_eq!(quote_plus("daft punk*~é"), "daft+punk%2A~%C3%A9");
    }

    #[test]
    fn lines_split_like_python() {
        assert_eq!(
            python_splitlines("a\r\nb\rc\u{2028}d\n"),
            ["a", "b", "c", "d"]
        );
        assert_eq!(python_splitlines("a\n\nb"), ["a", "", "b"]);
        assert!(python_splitlines("").is_empty());
    }

    #[test]
    fn a_netloc_needs_no_scheme() {
        assert_eq!(
            url_netloc("//i.discogs.com/x").as_deref(),
            Some("i.discogs.com")
        );
        assert_eq!(
            url_netloc("https://i.discogs.com/x").as_deref(),
            Some("i.discogs.com")
        );
        assert_eq!(url_netloc("i.discogs.com/x"), None);
        assert_eq!(url_parts("//i.discogs.com/x"), None);
    }
}
