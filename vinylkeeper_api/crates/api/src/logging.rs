//! Logs written as app/core/logging.py writes them on the console, the only output the log viewer reads:
//! `2026-12-07 06:15:22 +0100 - INFO -  wishlist.rs:142 - Activity: bob ...`. The error lines of
//! app/core/handlers.py are written here too, once the response is known, with who made the
//! request.

use std::cell::RefCell;
use std::fmt;

use axum::extract::{MatchedPath, Request, State};
use axum::http::{Method, StatusCode};
use axum::middleware::Next;
use axum::response::Response;
use serde_json::Value;
use tracing::{Event, Level, Subscriber};
use tracing_subscriber::fmt::format::Writer;
use tracing_subscriber::fmt::{FmtContext, FormatEvent, FormatFields};
use tracing_subscriber::registry::LookupSpan;
use vinylkeeper_domain::text::{mask_email, python_repr};

use crate::error::{ErrorKind, ErrorReport};

/// LOG_DATE_FORMAT: the offset of the local clock (TZ of the container), daylight
/// saving time included
const DATE_FORMAT: &str = "%Y-%m-%d %H:%M:%S %z";

/// The `default` formatter of the console handler, its two spaces before the file included.
/// Only the message is written: the fields of an event stay out, as `extra=` does in Python.
pub struct PythonFormat;

impl<S, N> FormatEvent<S, N> for PythonFormat
where
    S: Subscriber + for<'a> LookupSpan<'a>,
    N: for<'a> FormatFields<'a> + 'static,
{
    fn format_event(
        &self,
        _: &FmtContext<'_, S, N>,
        mut writer: Writer<'_>,
        event: &Event<'_>,
    ) -> fmt::Result {
        let metadata = event.metadata();
        let file = metadata
            .file()
            .map_or("unknown", |path| path.rsplit('/').next().unwrap_or(path));
        write!(
            writer,
            "{} - {} -  {}:{} - ",
            jiff::ZonedDateTime::now().strftime(DATE_FORMAT),
            level_name(*metadata.level()),
            file,
            metadata.line().unwrap_or(0)
        )?;
        let mut message = MessageVisitor(String::new());
        event.record(&mut message);
        // Whatever the line quotes (an SMTP error names its recipient), no address leaves
        writeln!(writer, "{}", mask_email(&message.0))
    }
}

/// The names of the logging module
fn level_name(level: Level) -> &'static str {
    match level {
        Level::ERROR => "ERROR",
        Level::WARN => "WARNING",
        Level::INFO => "INFO",
        Level::DEBUG | Level::TRACE => "DEBUG",
    }
}

struct MessageVisitor(String);

impl tracing::field::Visit for MessageVisitor {
    fn record_debug(&mut self, field: &tracing::field::Field, value: &dyn fmt::Debug) {
        if field.name() == "message" {
            self.0 = format!("{value:?}");
        }
    }

    fn record_str(&mut self, field: &tracing::field::Field, value: &str) {
        if field.name() == "message" {
            value.clone_into(&mut self.0);
        }
    }
}

tokio::task_local! {
    /// Who the request is from: the username once the session is known, the masked email on the
    /// routes without a session that receive one
    static ACTOR: RefCell<Option<String>>;
}

/// A username, or an email masked with mask_email: never a password, a token or a full address
pub fn set_actor(who: impl Into<String>) {
    let who = who.into();
    // Outside a request (a test calling a handler directly) there is no one to remember
    let _ = ACTOR.try_with(|actor| *actor.borrow_mut() = Some(who));
}

fn actor() -> String {
    ACTOR
        .try_with(|actor| actor.borrow().clone())
        .ok()
        .flatten()
        .unwrap_or_else(|| "anonymous".to_owned())
}

/// The route template of the request, kept on its response for the log of an unexpected error:
/// a path can carry a share token. Layered on the routes, where the template is known.
pub async fn remember_route(request: Request, next: Next) -> Response {
    let route = request.extensions().get::<MatchedPath>().cloned();
    let mut response = next.run(request).await;
    if let Some(route) = route {
        response.extensions_mut().insert(route);
    }
    response
}

/// Every request starts with no one, and an error response gets the line of app/core/handlers.py
pub async fn log_errors(State(production): State<bool>, request: Request, next: Next) -> Response {
    let method = request.method().clone();
    ACTOR
        .scope(RefCell::new(None), async move {
            let response = next.run(request).await;
            if let Some(report) = response.extensions().get::<ErrorReport>() {
                let route = response.extensions().get::<MatchedPath>();
                log_error(report, &method, route.map(MatchedPath::as_str), production);
            }
            response
        })
        .await
}

fn log_error(report: &ErrorReport, method: &Method, route: Option<&str>, production: bool) {
    let not_found = matches!(
        report.status,
        StatusCode::NOT_FOUND | StatusCode::METHOD_NOT_ALLOWED
    );
    let file = format!("{}:{}", report.location.file(), report.location.line());
    match &report.kind {
        ErrorKind::App { logged } => {
            if !logged || (production && not_found) {
                return;
            }
            let mut line = format!(
                "AppException (code {}) by {}: {} - File: {file}",
                report.code,
                actor(),
                report.message
            );
            if !report.details.is_empty() {
                line.push_str(" - Details: ");
                python_repr_map(&mut line, &report.details);
            }
            tracing::error!("{}", mask_email(&line));
        }
        ErrorKind::Validation { errors } => {
            let errors = errors
                .as_deref()
                .map(|errors| format!(": {errors}"))
                .unwrap_or_default();
            tracing::error!(
                "{}",
                mask_email(&format!(
                    "Validation error by {}{errors} - File: {file}",
                    actor()
                ))
            );
        }
        ErrorKind::Routing => {
            if production && not_found {
                return;
            }
            tracing::error!(
                "HTTP {} by {} - {} | {file}",
                report.status.as_u16(),
                actor(),
                report.message
            );
        }
        ErrorKind::Unhandled { cause } => {
            tracing::error!(
                "Unhandled exception occurred on {method} {} by {} - File: {file}\n{cause}",
                route.map_or("?", router_path),
                actor()
            );
            // Uvicorn writes the error a second time once the response is sent
            tracing::error!("Exception in ASGI application\n{cause}");
        }
    }
}

/// The route template inside its router, as FastAPI gives it: `/api/collections/add` is `/add`
fn router_path(route: &str) -> &str {
    route
        .strip_prefix("/api/")
        .and_then(|rest| rest.find('/').map(|slash| rest.split_at(slash).1))
        .unwrap_or(route)
}

/// The details as Python prints a dict: `{'collection_id': 3, 'name': 'Jazz'}`
fn python_repr_map(out: &mut String, map: &serde_json::Map<String, Value>) {
    out.push('{');
    for (index, (key, value)) in map.iter().enumerate() {
        if index > 0 {
            out.push_str(", ");
        }
        out.push_str(&python_repr(key));
        out.push_str(": ");
        python_repr_value(out, value);
    }
    out.push('}');
}

fn python_repr_value(out: &mut String, value: &Value) {
    match value {
        Value::Null => out.push_str("None"),
        Value::Bool(true) => out.push_str("True"),
        Value::Bool(false) => out.push_str("False"),
        Value::Number(number) => out.push_str(&number.to_string()),
        Value::String(text) => out.push_str(&python_repr(text)),
        Value::Array(items) => {
            out.push('[');
            for (index, item) in items.iter().enumerate() {
                if index > 0 {
                    out.push_str(", ");
                }
                python_repr_value(out, item);
            }
            out.push(']');
        }
        Value::Object(map) => python_repr_map(out, map),
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn a_route_is_named_inside_its_router() {
        assert_eq!(
            router_path("/api/collections/update/{collection_id}"),
            "/update/{collection_id}"
        );
        assert_eq!(
            router_path("/api/external-references/wishlist"),
            "/wishlist"
        );
        assert_eq!(router_path("/health"), "/health");
    }

    #[test]
    fn details_are_printed_as_a_python_dict() {
        let mut out = String::new();
        let details = json!({"collection_id": 3, "name": "It's", "ok": true, "none": null,
                             "list": [1.5, "a\nb"]});
        python_repr_map(&mut out, details.as_object().unwrap());
        assert_eq!(
            out,
            r#"{'collection_id': 3, 'name': "It's", 'ok': True, 'none': None, 'list': [1.5, 'a\nb']}"#
        );
    }

    /// A writer keeping the lines, for the formatter
    #[derive(Clone, Default)]
    struct Lines(std::sync::Arc<std::sync::Mutex<Vec<u8>>>);

    impl std::io::Write for Lines {
        fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
            self.0.lock().unwrap().extend_from_slice(bytes);
            Ok(bytes.len())
        }

        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }

    #[test]
    fn no_line_holds_an_email_address() {
        let lines = Lines::default();
        let writer = lines.clone();
        let subscriber = tracing_subscriber::fmt()
            .event_format(PythonFormat)
            .with_writer(move || writer.clone())
            .finish();
        tracing::subscriber::with_default(subscriber, || {
            tracing::error!("Failed to send welcome email: 550 rejected zoe.martin@example.org");
        });
        let written = String::from_utf8(lines.0.lock().unwrap().clone()).unwrap();
        assert!(
            written.ends_with("550 rejected zoe.martin@***\n"),
            "{written}"
        );
    }
}
