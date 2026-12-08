//! Discogs payloads read the way the Python services read them: `x or ""`, `str(x)`, `d.get(k)`,
//! iteration over whatever came, then the checks of the Pydantic model built from it. Where
//! Python raises (AttributeError, TypeError, a ValidationError of the model), these give a
//! `Shape` error, and the caller does what the Python code does with the exception.

use serde_json::Value;
use vinylkeeper_domain::text::{python_float_repr, python_repr};

/// What Python raises on a payload of an unexpected shape
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("{0}")]
pub struct Shape(pub String);

/// The name of the Python type json.loads gives for this value
pub fn type_name(value: &Value) -> &'static str {
    match value {
        Value::Null => "NoneType",
        Value::Bool(_) => "bool",
        Value::Number(number) if is_float(number) => "float",
        Value::Number(_) => "int",
        Value::String(_) => "str",
        Value::Array(_) => "list",
        Value::Object(_) => "dict",
    }
}

/// arbitrary_precision keeps the number as written: a float has a point or an exponent
fn is_float(number: &serde_json::Number) -> bool {
    number.to_string().contains(['.', 'e', 'E'])
}

pub fn truthy(value: &Value) -> bool {
    match value {
        Value::Null => false,
        Value::Bool(flag) => *flag,
        Value::Number(number) => number.as_f64().is_some_and(|n| n != 0.0),
        Value::String(text) => !text.is_empty(),
        Value::Array(items) => !items.is_empty(),
        Value::Object(map) => !map.is_empty(),
    }
}

/// `x or default`, None standing for the default
pub fn or_none(value: Option<&Value>) -> Option<&Value> {
    value.filter(|value| truthy(value))
}

/// `str(x)`
pub fn py_str(value: &Value) -> String {
    match value {
        Value::String(text) => text.clone(),
        other => py_repr(other),
    }
}

/// `repr(x)`, which `str()` of a list or a dict uses for their items
fn py_repr(value: &Value) -> String {
    match value {
        Value::Null => "None".to_owned(),
        Value::Bool(true) => "True".to_owned(),
        Value::Bool(false) => "False".to_owned(),
        Value::Number(number) if is_float(number) => {
            python_float_repr(number.as_f64().unwrap_or(f64::NAN))
        }
        Value::Number(number) => number.to_string(),
        Value::String(text) => python_repr(text),
        Value::Array(items) => {
            let items: Vec<String> = items.iter().map(py_repr).collect();
            format!("[{}]", items.join(", "))
        }
        Value::Object(map) => {
            let items: Vec<String> = map
                .iter()
                .map(|(key, value)| format!("{}: {}", python_repr(key), py_repr(value)))
                .collect();
            format!("{{{}}}", items.join(", "))
        }
    }
}

/// `d.get(key)`: None when the key is missing, Shape when the value is no dict
pub fn get<'a>(value: &'a Value, key: &str) -> Result<Option<&'a Value>, Shape> {
    match value {
        Value::Object(map) => Ok(map.get(key)),
        other => Err(no_attribute(other, "get")),
    }
}

pub fn no_attribute(value: &Value, attribute: &str) -> Shape {
    Shape(format!(
        "'{}' object has no attribute '{attribute}'",
        type_name(value)
    ))
}

/// `int(x or default)`: an int, a float cut toward zero, a bool, or a text of digits (surrounding
/// spaces and single underscores allowed); a falsy value gives the default
pub fn py_int(value: Option<&Value>, default: i64) -> Result<i64, Shape> {
    let Some(value) = or_none(value) else {
        return Ok(default);
    };
    let refused = || Shape(format!("invalid literal for int(): {}", py_repr(value)));
    match value {
        Value::Bool(flag) => Ok(i64::from(*flag)),
        Value::Number(number) if is_float(number) => match number.as_f64() {
            // `as` saturates beyond i64, which no counter reaches
            Some(float) if float.is_finite() => Ok(float.trunc() as i64),
            _ => Err(Shape("cannot convert float infinity to integer".to_owned())),
        },
        Value::Number(number) => Ok(number.as_i64().unwrap_or(i64::MAX)),
        Value::String(text) => {
            let text = text.trim();
            let digits = text.strip_prefix(['-', '+']).unwrap_or(text);
            let well_formed = !digits.is_empty()
                && !digits.starts_with('_')
                && !digits.ends_with('_')
                && !digits.contains("__")
                && digits.chars().all(|c| c.is_ascii_digit() || c == '_');
            if !well_formed {
                return Err(refused());
            }
            let cleaned: String = text.chars().filter(|c| *c != '_').collect();
            Ok(cleaned.parse().unwrap_or(if text.starts_with('-') {
                i64::MIN
            } else {
                i64::MAX
            }))
        }
        Value::Null | Value::Array(_) | Value::Object(_) => Err(Shape(format!(
            "int() argument must be a string, a bytes-like object or a real number, not '{}'",
            type_name(value)
        ))),
    }
}

/// `for item in x`: the items of a list, the characters of a str, the keys of a dict
pub fn items(value: &Value) -> Result<Vec<Value>, Shape> {
    match value {
        Value::Array(items) => Ok(items.clone()),
        Value::String(text) => Ok(text.chars().map(|c| Value::from(c.to_string())).collect()),
        Value::Object(map) => Ok(map.keys().map(|key| Value::from(key.as_str())).collect()),
        other => Err(Shape(format!(
            "'{}' object is not iterable",
            type_name(other)
        ))),
    }
}

/// `x[0]` of a value known to be truthy
pub fn first(value: &Value) -> Result<Value, Shape> {
    match value {
        Value::Array(items) => items
            .first()
            .cloned()
            .ok_or_else(|| Shape("list index out of range".to_owned())),
        Value::String(text) => Ok(Value::from(
            text.chars().next().map(String::from).unwrap_or_default(),
        )),
        Value::Object(_) => Err(Shape("0".to_owned())),
        other => Err(Shape(format!(
            "'{}' object is not subscriptable",
            type_name(other)
        ))),
    }
}

/// A value used as a str (`.strip()`, `.lower()`, a regex): falsy gives "", as `x or ""` does
pub fn text_or_empty(value: Option<&Value>, attribute: &str) -> Result<String, Shape> {
    match or_none(value) {
        None => Ok(String::new()),
        Some(Value::String(text)) => Ok(text.clone()),
        Some(other) => Err(no_attribute(other, attribute)),
    }
}

/// A `str` field of a Pydantic model
pub fn required_text(value: &Value) -> Result<String, Shape> {
    match value {
        Value::String(text) => Ok(text.clone()),
        other => Err(Shape(format!(
            "Input should be a valid string, got {}",
            type_name(other)
        ))),
    }
}

/// An `Optional[str]` field of a Pydantic model
pub fn optional_text(value: Option<&Value>) -> Result<Option<String>, Shape> {
    match value {
        None | Some(Value::Null) => Ok(None),
        Some(value) => required_text(value).map(Some),
    }
}

/// A `List[str]` field of a Pydantic model
pub fn text_list(value: &Value) -> Result<Vec<String>, Shape> {
    match value {
        Value::Array(items) => items.iter().map(required_text).collect(),
        other => Err(Shape(format!(
            "Input should be a valid list, got {}",
            type_name(other)
        ))),
    }
}

/// `list(dict.fromkeys(values))`: the first of equal values kept, in order. Python's equality:
/// 1, 1.0 and True are one key. A list or a dict cannot be a key.
pub fn unique(values: Vec<Value>) -> Result<Vec<Value>, Shape> {
    let mut kept: Vec<Value> = Vec::with_capacity(values.len());
    for value in values {
        if matches!(value, Value::Array(_) | Value::Object(_)) {
            return Err(Shape(format!("unhashable type: '{}'", type_name(&value))));
        }
        if !kept.iter().any(|known| py_eq(known, &value)) {
            kept.push(value);
        }
    }
    Ok(kept)
}

/// `==` between two values json.loads gives
pub fn py_eq(left: &Value, right: &Value) -> bool {
    let number = |value: &Value| match value {
        Value::Bool(flag) => Some(f64::from(u8::from(*flag))),
        Value::Number(number) => number.as_f64(),
        _ => None,
    };
    match (number(left), number(right)) {
        (Some(a), Some(b)) => a == b,
        _ => left == right,
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn values_read_like_python() {
        assert_eq!(py_str(&json!(1972)), "1972");
        assert_eq!(py_str(&json!(null)), "None");
        assert_eq!(py_str(&json!(["a", 1, true])), "['a', 1, True]");
        assert!(!truthy(&json!(0.0)) && truthy(&json!(" ")));
        assert_eq!(
            unique(vec![json!(1), json!(true), json!("1"), json!(1.0)]).unwrap(),
            [json!(1), json!("1")]
        );
        assert!(unique(vec![json!([])]).is_err());
        assert_eq!(items(&json!("ab")).unwrap(), [json!("a"), json!("b")]);
        assert_eq!(
            get(&json!([1]), "x").unwrap_err().0,
            "'list' object has no attribute 'get'"
        );
    }
}
