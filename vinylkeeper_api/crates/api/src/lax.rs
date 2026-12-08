//! Numbers read as Pydantic reads them in lax mode, the mode of FastAPI's request bodies: a
//! number may come as text, a bool counts as 1 or 0, an int may come as a float without
//! fractional part.

use serde_json::Value;
use vinylkeeper_domain::text::float_literal;

/// Above this many digits Python refuses to convert a text to an int (sys.int_info), and
/// Pydantic answers int_parsing_size
const MAX_DIGITS: usize = 4300;

/// pydantic-core's str_as_int: surrounding whitespace removed, a fractional part of zeros
/// dropped, a sign, then digits with single underscores between them. An int beyond i64 is
/// valid for Pydantic: it saturates here, which keeps it beyond every integer column.
pub fn int_text(text: &str) -> Option<i64> {
    let text = text.trim();
    let whole = match text.split_once('.') {
        Some((whole, fraction)) if !fraction.is_empty() && fraction.bytes().all(|b| b == b'0') => {
            whole
        }
        Some(_) => return None,
        None => text,
    };
    let (negative, digits) = match whole.as_bytes().first() {
        Some(b'-') => (true, &whole[1..]),
        Some(b'+') => (false, &whole[1..]),
        _ => (false, whole),
    };
    if !well_formed(digits) {
        return None;
    }
    let digits: String = digits.chars().filter(|c| *c != '_').collect();
    if digits.len() > MAX_DIGITS {
        return None;
    }
    // The magnitude saturates at i64::MAX, then takes its sign
    let magnitude = digits.trim_start_matches('0');
    let value = if magnitude.is_empty() {
        0
    } else {
        magnitude.parse::<i64>().unwrap_or(i64::MAX)
    };
    Some(if negative { -value } else { value })
}

/// An int field: a JSON int, a float equal to an int, a bool or a text
pub fn int_value(value: &Value) -> Option<i64> {
    match value {
        Value::Number(number) => {
            // arbitrary_precision keeps the number as written
            let written = number.to_string();
            if written.contains(['.', 'e', 'E']) {
                let float = number.as_f64()?;
                // `as` saturates, like an int too large for i64 that Pydantic accepts
                (float.is_finite() && float.fract() == 0.0).then_some(float as i64)
            } else {
                int_text(&written)
            }
        }
        Value::Bool(flag) => Some(i64::from(*flag)),
        Value::String(text) => int_text(text),
        Value::Null | Value::Array(_) | Value::Object(_) => None,
    }
}

/// A bool field: true, false, 1, 1.0, 0, or one of the words of Pydantic in any case
pub fn bool_value(value: &Value) -> Option<bool> {
    const TRUE: [&str; 6] = ["1", "on", "t", "true", "y", "yes"];
    const FALSE: [&str; 6] = ["0", "off", "f", "false", "n", "no"];
    match value {
        Value::Bool(flag) => Some(*flag),
        Value::Number(number) => match number.as_f64() {
            Some(1.0) => Some(true),
            Some(0.0) => Some(false),
            _ => None,
        },
        Value::String(text) => {
            let word = text.to_lowercase();
            if TRUE.contains(&word.as_str()) {
                Some(true)
            } else if FALSE.contains(&word.as_str()) {
                Some(false)
            } else {
                None
            }
        }
        Value::Null | Value::Array(_) | Value::Object(_) => None,
    }
}

/// A float field: a JSON number, a bool or a text
pub fn float_value(value: &Value) -> Option<f64> {
    match value {
        Value::Number(number) => number.as_f64(),
        Value::Bool(flag) => Some(f64::from(u8::from(*flag))),
        Value::String(text) => float_literal(text.trim()),
        Value::Null | Value::Array(_) | Value::Object(_) => None,
    }
}

/// ASCII digits, an underscore only between two digits
fn well_formed(digits: &str) -> bool {
    let bytes = digits.as_bytes();
    let (Some(first), Some(last)) = (bytes.first(), bytes.last()) else {
        return false;
    };
    first.is_ascii_digit()
        && last.is_ascii_digit()
        && bytes.iter().all(|b| b.is_ascii_digit() || *b == b'_')
        && !digits.contains("__")
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    // Answers of pydantic 2 to the same inputs, read in Python mode like FastAPI's bodies

    #[test]
    fn ints_come_in_many_forms() {
        assert_eq!(int_value(&json!(2)), Some(2));
        assert_eq!(int_value(&json!(2.0)), Some(2));
        assert_eq!(int_value(&json!("2")), Some(2));
        assert_eq!(int_value(&json!("2.0")), Some(2));
        assert_eq!(int_value(&json!(true)), Some(1));
        assert_eq!(int_value(&json!(false)), Some(0));
        assert_eq!(int_value(&json!(2.5)), None);
        assert_eq!(int_value(&json!(null)), None);
        assert_eq!(int_value(&json!([2])), None);
    }

    #[test]
    fn huge_ints_stay_huge() {
        assert_eq!(int_text(&"9".repeat(30)), Some(i64::MAX));
        assert_eq!(int_text(&format!("-{}", "9".repeat(30))), Some(-i64::MAX));
        assert_eq!(int_value(&json!(2_147_483_648_u64)), Some(2_147_483_648));
        assert_eq!(int_text(&"1".repeat(4301)), None);
    }

    #[test]
    fn floats_come_in_many_forms() {
        assert_eq!(float_value(&json!(48)), Some(48.0));
        assert_eq!(float_value(&json!(" 48.5 ")), Some(48.5));
        assert_eq!(float_value(&json!("4_8")), Some(48.0));
        assert_eq!(float_value(&json!("48.")), Some(48.0));
        assert_eq!(float_value(&json!(true)), Some(1.0));
        assert_eq!(float_value(&json!("0x10")), None);
        assert_eq!(float_value(&json!("")), None);
        assert_eq!(float_value(&json!([1])), None);
    }
}
