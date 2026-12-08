//! Values written in JSON exactly as pydantic-core writes them in the FastAPI responses.

use serde::{Serialize, Serializer};
use serde_json::value::RawValue;
use time::OffsetDateTime;

/// A float as pydantic-core writes it. Decimal notation from 1e-5 included to 1e16 excluded
/// (`0.00001`, `1000000000000000.0`), scientific notation beyond with a signed exponent (`1e-6`,
/// `1e+16`). serde_json would write `1e-5` and `1e16`. The digits are the shortest that read
/// back as the same float, in both languages.
pub fn python_float(value: f64) -> String {
    if !value.is_finite() {
        // ser_json_inf_nan defaults to null
        return "null".to_owned();
    }
    if value == 0.0 {
        return if value.is_sign_negative() {
            "-0.0"
        } else {
            "0.0"
        }
        .to_owned();
    }
    // Rust writes the shortest digits too, as `-4.8856614e1`
    let scientific = format!("{value:e}");
    let Some((mantissa, exponent)) = scientific.split_once('e') else {
        return scientific;
    };
    let Ok(exponent) = exponent.parse::<i32>() else {
        return scientific;
    };
    let sign = if mantissa.starts_with('-') { "-" } else { "" };
    let digits: String = mantissa.chars().filter(char::is_ascii_digit).collect();

    if (-5..16).contains(&exponent) {
        let point = exponent + 1;
        if point <= 0 {
            let zeros = "0".repeat(point.unsigned_abs() as usize);
            format!("{sign}0.{zeros}{digits}")
        } else {
            let point = point as usize;
            if digits.len() <= point {
                let zeros = "0".repeat(point - digits.len());
                format!("{sign}{digits}{zeros}.0")
            } else {
                format!("{sign}{}.{}", &digits[..point], &digits[point..])
            }
        }
    } else {
        let exponent_sign = if exponent < 0 { '-' } else { '+' };
        let exponent = exponent.unsigned_abs();
        match digits.split_at(1) {
            (first, "") => format!("{sign}{first}e{exponent_sign}{exponent}"),
            (first, rest) => format!("{sign}{first}.{rest}e{exponent_sign}{exponent}"),
        }
    }
}

/// A UTC datetime as Pydantic writes it: microseconds only when they are not zero, then `Z`
pub fn pydantic_datetime(value: &OffsetDateTime) -> String {
    let value = value.to_offset(time::UtcOffset::UTC);
    let (year, month, day) = (value.year(), u8::from(value.month()), value.day());
    let (hour, minute, second, micros) = value.to_hms_micro();
    let base = format!("{year:04}-{month:02}-{day:02}T{hour:02}:{minute:02}:{second:02}");
    match micros {
        0 => format!("{base}Z"),
        micros => format!("{base}.{micros:06}Z"),
    }
}

pub fn serialize_float<S: Serializer>(value: &f64, serializer: S) -> Result<S::Ok, S::Error> {
    let raw = RawValue::from_string(python_float(*value)).map_err(serde::ser::Error::custom)?;
    raw.serialize(serializer)
}

pub fn serialize_optional_float<S: Serializer>(
    value: &Option<f64>,
    serializer: S,
) -> Result<S::Ok, S::Error> {
    match value {
        Some(value) => serialize_float(value, serializer),
        None => serializer.serialize_none(),
    }
}

pub fn serialize_datetime<S: Serializer>(
    value: &OffsetDateTime,
    serializer: S,
) -> Result<S::Ok, S::Error> {
    serializer.serialize_str(&pydantic_datetime(value))
}

pub fn serialize_optional_datetime<S: Serializer>(
    value: &Option<OffsetDateTime>,
    serializer: S,
) -> Result<S::Ok, S::Error> {
    match value {
        Some(value) => serialize_datetime(value, serializer),
        None => serializer.serialize_none(),
    }
}

#[cfg(test)]
mod tests {

    use super::*;

    #[test]
    fn floats_match_pydantic_core() {
        // Expected values from pydantic_core.to_json 2.50
        let cases = [
            (1e-5, "0.00001"),
            (2.5e-5, "0.000025"),
            (-2.5e-5, "-0.000025"),
            (1e-6, "1e-6"),
            (1.5e-7, "1.5e-7"),
            (1e-10, "1e-10"),
            (1e15, "1000000000000000.0"),
            (1e16, "1e+16"),
            (1e22, "1e+22"),
            (0.1, "0.1"),
            (100.0, "100.0"),
            (48.856614, "48.856614"),
            (-0.0, "-0.0"),
            (0.0, "0.0"),
            (123456789012345680.0, "1.2345678901234568e+17"),
            (5e-324, "5e-324"),
            (1.7976931348623157e308, "1.7976931348623157e+308"),
            (0.30000000000000004, "0.30000000000000004"),
        ];
        for (value, expected) in cases {
            assert_eq!(python_float(value), expected, "{value:e}");
        }
    }

    #[test]
    fn datetimes_match_pydantic() {
        let at = |micros| {
            time::macros::datetime!(2026-02-02 10:00:00 UTC) + time::Duration::microseconds(micros)
        };
        assert_eq!(pydantic_datetime(&at(0)), "2026-02-02T10:00:00Z");
        assert_eq!(
            pydantic_datetime(&at(120_000)),
            "2026-02-02T10:00:00.120000Z"
        );
        assert_eq!(
            pydantic_datetime(&at(123_456)),
            "2026-02-02T10:00:00.123456Z"
        );
    }
}
