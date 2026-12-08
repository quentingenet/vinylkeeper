//! Checks of the fields of request bodies, on the JSON value as json.loads gives it, the way
//! Pydantic validates them in lax mode. Each serde field takes one function: the `field!` macro
//! makes it from a check.

use serde_json::Value;
use vinylkeeper_domain::text::python_strip;

use crate::lax::{bool_value, int_value};

/// The deserializers of the fields: one per rule, since serde takes a function per field
macro_rules! field {
    ($name:ident -> $output:ty, |$value:ident| $check:expr) => {
        fn $name<'de, D: serde::Deserializer<'de>>(deserializer: D) -> Result<$output, D::Error> {
            let $value = <serde_json::Value as serde::Deserialize>::deserialize(deserializer)?;
            $check.map_err(<D::Error as serde::de::Error>::custom)
        }
    };
}
pub(crate) use field;

/// A str field: a JSON string only, its length counted before the strip, then not blank
pub(crate) fn text(value: Value, max: usize) -> Result<String, &'static str> {
    let Value::String(text) = value else {
        return Err("not a string");
    };
    let length = text.chars().count();
    if length == 0 || length > max {
        return Err("bad length");
    }
    let stripped = python_strip(&text);
    if stripped.is_empty() {
        return Err("blank");
    }
    Ok(stripped.to_owned())
}

/// An Optional[str] with a max length: null, or a string kept as sent
pub(crate) fn optional_text(value: Value, max: usize) -> Result<Option<String>, &'static str> {
    match value {
        Value::Null => Ok(None),
        Value::String(text) if text.chars().count() <= max => Ok(Some(text)),
        _ => Err("not a string, or too long"),
    }
}

/// A key of an update model: null is kept as null, any other value goes through `check`
pub(crate) fn sent<T>(
    value: Value,
    check: impl FnOnce(Value) -> Result<T, &'static str>,
) -> Result<Option<Option<T>>, &'static str> {
    if value.is_null() {
        return Ok(Some(None));
    }
    check(value).map(|value| Some(Some(value)))
}

/// A bool field
pub(crate) fn boolean(value: Value) -> Result<bool, &'static str> {
    bool_value(&value).ok_or("not a boolean")
}

/// int | None with gt=0
pub(crate) fn optional_id(value: Value) -> Result<Option<i64>, &'static str> {
    if value.is_null() {
        return Ok(None);
    }
    match int_value(&value) {
        Some(id) if id > 0 => Ok(Some(id)),
        _ => Err("not an int above 0"),
    }
}
