//! OAuth 1.0a as VinylKeeper speaks it with Discogs (app/services/discogs_oauth_service.py):
//! PLAINTEXT signatures over HTTPS, as Discogs allows.

use crate::text::{parse_qsl, quote, quote_plus};

/// Where the member authorizes VinylKeeper on discogs.com
pub const AUTHORIZE_URL: &str = "https://www.discogs.com/oauth/authorize";
/// Paths of the API, after DISCOGS_API_URL
pub const REQUEST_TOKEN_PATH: &str = "/oauth/request_token";
pub const ACCESS_TOKEN_PATH: &str = "/oauth/access_token";
pub const IDENTITY_PATH: &str = "/oauth/identity";
/// A member who leaves the Discogs page open longer starts again
pub const REQUEST_LIFETIME_MINUTES: i64 = 15;

/// What one signature needs, the nonce and the timestamp drawn by the caller
#[derive(Debug, Clone, Copy)]
pub struct Signature<'a> {
    pub consumer_key: &'a str,
    pub consumer_secret: &'a str,
    pub token: Option<&'a str>,
    pub token_secret: &'a str,
    /// oauth_callback or oauth_verifier
    pub extra: Option<(&'a str, &'a str)>,
    pub nonce: &'a str,
    pub timestamp: i64,
}

/// The Authorization header (oauth_header): the PLAINTEXT signature is the consumer secret and
/// the token secret, each percent-encoded, joined by `&`; every value is then percent-encoded
pub fn authorization_header(signature: &Signature<'_>) -> String {
    let timestamp = signature.timestamp.to_string();
    let mut params: Vec<(&str, &str)> = vec![
        ("oauth_consumer_key", signature.consumer_key),
        ("oauth_nonce", signature.nonce),
        ("oauth_signature_method", "PLAINTEXT"),
        ("oauth_timestamp", &timestamp),
        ("oauth_version", "1.0"),
    ];
    // An empty token counts as none, as Python's truth test sees it
    if let Some(token) = signature.token.filter(|token| !token.is_empty()) {
        params.push(("oauth_token", token));
    }
    if let Some(extra) = signature.extra {
        params.push(extra);
    }
    let plaintext = format!(
        "{}&{}",
        quote(signature.consumer_secret),
        quote(signature.token_secret)
    );
    params.push(("oauth_signature", &plaintext));
    let fields: Vec<String> = params
        .iter()
        .map(|(key, value)| format!("{key}=\"{}\"", quote(value)))
        .collect();
    format!("OAuth {}", fields.join(", "))
}

/// The page where the member authorizes the request token
pub fn authorize_url(request_token: &str) -> String {
    format!("{AUTHORIZE_URL}?oauth_token={}", quote_plus(request_token))
}

/// The callback of the iOS app: the one of the native app with app=ios, any earlier `app`
/// removed. Discogs sends the member back to it unchanged, and the page relays to the app.
pub fn ios_callback(native_callback: &str) -> String {
    let (rest, fragment) = native_callback
        .split_once('#')
        .unwrap_or((native_callback, ""));
    let (base, query) = rest.split_once('?').unwrap_or((rest, ""));
    let mut pairs: Vec<(String, String)> = parse_qsl(query)
        .into_iter()
        .filter(|(key, _)| key != "app")
        .collect();
    pairs.push(("app".to_owned(), "ios".to_owned()));
    let query: Vec<String> = pairs
        .iter()
        .map(|(key, value)| format!("{}={}", quote_plus(key), quote_plus(value)))
        .collect();
    let mut url = format!("{base}?{}", query.join("&"));
    if !fragment.is_empty() {
        url.push('#');
        url.push_str(fragment);
    }
    url
}

/// The first value of each key of a token answer (parse_qs of the form-encoded body)
pub fn token_values(body: &str) -> Vec<(String, String)> {
    let mut values: Vec<(String, String)> = Vec::new();
    for (key, value) in parse_qsl(body) {
        if !values.iter().any(|(known, _)| *known == key) {
            values.push((key, value));
        }
    }
    values
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Values of oauth_header with secrets.token_hex and time.time patched
    #[test]
    fn headers_are_signed_like_python() {
        let request = Signature {
            consumer_key: "ck",
            consumer_secret: "s&cret é",
            token: None,
            token_secret: "",
            extra: Some(("oauth_callback", "https://example.org/cb?a=1")),
            nonce: "00ff",
            timestamp: 1_765_000_000,
        };
        assert_eq!(
            authorization_header(&request),
            "OAuth oauth_consumer_key=\"ck\", oauth_nonce=\"00ff\", \
             oauth_signature_method=\"PLAINTEXT\", oauth_timestamp=\"1765000000\", \
             oauth_version=\"1.0\", \
             oauth_callback=\"https%3A%2F%2Fexample.org%2Fcb%3Fa%3D1\", \
             oauth_signature=\"s%2526cret%2520%25C3%25A9%26\""
        );
        let access = Signature {
            token: Some("rt"),
            token_secret: "ts",
            extra: Some(("oauth_verifier", "v")),
            ..request
        };
        assert!(authorization_header(&access).contains(
            "oauth_token=\"rt\", oauth_verifier=\"v\", oauth_signature=\"s%2526cret%2520%25C3%25A9%26ts\""
        ));
    }

    #[test]
    fn the_ios_callback_marks_the_app() {
        assert_eq!(
            ios_callback("https://example.org/discogs/callback"),
            "https://example.org/discogs/callback?app=ios"
        );
        assert_eq!(
            ios_callback("https://v.org/cb?app=android&x=a+b&empty=#top"),
            "https://v.org/cb?x=a+b&app=ios#top"
        );
    }

    #[test]
    fn token_answers_keep_the_first_value() {
        assert_eq!(
            token_values("oauth_token=a&oauth_token=b&oauth_token_secret=c%2Fd&x="),
            [
                ("oauth_token".to_owned(), "a".to_owned()),
                ("oauth_token_secret".to_owned(), "c/d".to_owned())
            ]
        );
        assert_eq!(
            authorize_url("a b"),
            "https://www.discogs.com/oauth/authorize?oauth_token=a+b"
        );
    }
}
