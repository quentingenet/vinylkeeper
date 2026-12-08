//! Messages of httpx kept in the logs, for the requests that leave the API

/// The message of httpx's HTTPStatusError
pub(crate) fn status_error(response: &reqwest::Response) -> String {
    let status = response.status();
    let kind = match status.as_u16() {
        100..=199 => "Informational response",
        300..=399 => "Redirect response",
        400..=499 => "Client error",
        _ => "Server error",
    };
    let mut message = format!(
        "{kind} '{} {}' for url '{}'\n",
        status.as_u16(),
        status.canonical_reason().unwrap_or_default(),
        response.url()
    );
    if status.is_redirection() {
        let location = response
            .headers()
            .get(reqwest::header::LOCATION)
            .and_then(|value| value.to_str().ok())
            .unwrap_or_default();
        message.push_str(&format!("Redirect location: '{location}'\n"));
    }
    message.push_str(&format!(
        "For more information check: https://developer.mozilla.org/en-US/docs/Web/HTTP/Status/{}",
        status.as_u16()
    ));
    message
}
