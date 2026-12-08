//! Pressing details of a Discogs /releases/{id} payload (app/utils/discogs_release.py), shared by
//! the album details and the enrichment.

use serde_json::Value;
use vinylkeeper_domain::discogs::strip_disambiguation_suffix;
use vinylkeeper_domain::text::python_strip;
use vinylkeeper_domain::unicode::{decimal_number, is_decimal, is_digit};

use crate::loose::{
    Shape, first, get, items, no_attribute, or_none, py_eq, py_str, text_or_empty, truthy, unique,
};

// Column sizes of the albums table
const COUNTRY_MAX_LENGTH: usize = 100;
const LABEL_MAX_LENGTH: usize = 512;
const CATNO_MAX_LENGTH: usize = 255;

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Edition {
    pub country: Option<String>,
    pub label: Option<String>,
    pub catno: Option<String>,
    pub formats: Vec<String>,
}

/// What is printed or etched on the record
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Marks {
    pub barcode: Option<String>,
    pub matrix: Vec<String>,
    /// 1972, 1972-05 or 1972-05-17
    pub released: Option<String>,
}

/// Format of a release as chips: '2 × Vinyl' for several discs, the descriptions ('LP', 'Album')
/// and the free text ('180 Gram'). 'Vinyl' alone tells nothing.
pub fn format_values(formats: Option<&Value>) -> Result<Vec<String>, Shape> {
    let mut values: Vec<Value> = Vec::new();
    let Some(Value::Array(formats)) = formats else {
        return Ok(Vec::new());
    };
    for format in formats {
        if !format.is_object() {
            continue;
        }
        let name = or_none(get(format, "name")?).cloned();
        let quantity = or_none(get(format, "qty")?).map_or_else(|| "1".to_owned(), py_str);
        if many(&quantity)? {
            let name = name.as_ref().map_or_else(|| "Vinyl".to_owned(), py_str);
            values.push(Value::from(format!("{quantity} × {name}")));
        } else {
            let name = name.unwrap_or_else(|| Value::from(""));
            if name != "Vinyl" {
                values.push(name);
            }
        }
        if let Some(descriptions) = or_none(get(format, "descriptions")?) {
            values.extend(items(descriptions)?);
        }
        values.push(or_none(get(format, "text")?).cloned().unwrap_or_default());
    }
    let mut kept = Vec::new();
    for value in values.iter().filter(|value| truthy(value)) {
        let Value::String(text) = value else {
            return Err(no_attribute(value, "strip"));
        };
        let stripped = python_strip(text);
        if !stripped.is_empty() {
            kept.push(Value::from(stripped));
        }
    }
    Ok(unique(kept)?
        .into_iter()
        .filter_map(|value| value.as_str().map(str::to_owned))
        .collect())
}

/// `qty.isdigit() and int(qty) > 1`; int() raises on digits that are not decimal ('²')
fn many(quantity: &str) -> Result<bool, Shape> {
    if quantity.is_empty() || !quantity.chars().all(is_digit) {
        return Ok(false);
    }
    decimal_number(quantity)
        .map(|count| count > 1)
        .ok_or_else(|| {
            Shape(format!(
                "invalid literal for int() with base 10: '{quantity}'"
            ))
        })
}

/// Country, first label, catalogue number and format of a release
pub fn release_edition(data: &Value) -> Result<Edition, Shape> {
    let label_entry = match or_none(get(data, "labels")?) {
        Some(labels) => first(labels)?,
        None => Value::Object(serde_json::Map::new()),
    };
    let name = text_or_empty(get(&label_entry, "name")?, "sub")?;
    let label = truncate(&strip_disambiguation_suffix(&name), LABEL_MAX_LENGTH);
    let catno = text_or_empty(get(&label_entry, "catno")?, "lower")?;
    let country = text_or_empty(get(data, "country")?, "slice")?;
    Ok(Edition {
        country: Some(truncate(&country, COUNTRY_MAX_LENGTH)).filter(|text| !text.is_empty()),
        label: Some(label).filter(|text| !text.is_empty()),
        // Discogs writes "none" when there is no catalogue number
        catno: (!catno.is_empty() && catno.to_lowercase() != "none")
            .then(|| truncate(&catno, CATNO_MAX_LENGTH)),
        formats: format_values(get(data, "formats")?)?,
    })
}

fn truncate(text: &str, max: usize) -> String {
    text.chars().take(max).collect()
}

/// Barcode, matrix / runout of each side and release date
pub fn release_marks(data: &Value) -> Result<Marks, Shape> {
    let identifiers: Vec<Value> = match or_none(get(data, "identifiers")?) {
        Some(value) => items(value)?,
        None => Vec::new(),
    };
    let mut with_value = Vec::new();
    for identifier in &identifiers {
        if identifier.is_object() && or_none(get(identifier, "value")?).is_some() {
            with_value.push(identifier);
        }
    }
    let values = |kind: &str| -> Result<Vec<Value>, Shape> {
        let mut found = Vec::new();
        for identifier in &with_value {
            if get(identifier, "type")?.is_some_and(|value| py_eq(value, &Value::from(kind))) {
                let value = &identifier["value"];
                let Value::String(text) = value else {
                    return Err(no_attribute(value, "strip"));
                };
                found.push(Value::from(python_strip(text)));
            }
        }
        Ok(found)
    };
    let barcode = values("Barcode")?
        .into_iter()
        .next()
        .and_then(|value| value.as_str().map(str::to_owned));
    let matrix = unique(values("Matrix / Runout")?)?
        .into_iter()
        .filter_map(|value| value.as_str().map(str::to_owned))
        .collect();
    let released_text = or_none(get(data, "released")?)
        .map(py_str)
        .unwrap_or_default();
    // Discogs pads an unknown month or day with 00
    let mut released = python_strip(&released_text);
    while let Some(rest) = released.strip_suffix("-00") {
        released = rest;
    }
    Ok(Marks {
        barcode,
        matrix,
        released: is_release_date(released).then(|| released.to_owned()),
    })
}

/// `\d{4}(-\d{2}){0,2}` in full, decimal digits of any script
fn is_release_date(text: &str) -> bool {
    let chars: Vec<char> = text.chars().collect();
    let digits = |part: &[char]| part.iter().all(|&c| is_decimal(c));
    let Some((year, mut rest)) = chars.split_at_checked(4) else {
        return false;
    };
    if !digits(year) {
        return false;
    }
    for _ in 0..2 {
        match rest {
            ['-', a, b, tail @ ..] if is_decimal(*a) && is_decimal(*b) => rest = tail,
            _ => break,
        }
    }
    rest.is_empty()
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    // Answers of app/utils/discogs_release.py to the same payloads
    #[test]
    fn formats_become_chips() {
        let formats = json!([
            {"name": "Vinyl", "qty": "2", "descriptions": ["LP", "Album"], "text": "180 Gram "},
            {"name": "CD", "qty": 1, "descriptions": ["Album"]},
            {"name": "Vinyl", "descriptions": "EP"}
        ]);
        assert_eq!(
            format_values(Some(&formats)).unwrap(),
            ["2 × Vinyl", "LP", "Album", "180 Gram", "CD", "E", "P"]
        );
        assert!(format_values(Some(&json!([{"qty": "²"}]))).is_err());
        assert!(format_values(Some(&json!([{"text": 5}]))).is_err());
        assert!(format_values(Some(&json!("Vinyl"))).unwrap().is_empty());
    }

    #[test]
    fn an_edition_and_its_marks_are_read() {
        let release = json!({
            "country": "France",
            "labels": [{"name": "Columbia (2)", "catno": "none"}],
            "identifiers": [
                {"type": "Barcode", "value": " 724384960650 "},
                {"type": "Matrix / Runout", "value": "A1"},
                {"type": "Matrix / Runout", "value": "A1"},
                {"type": "Barcode", "value": ""}
            ],
            "released": "1972-05-00"
        });
        let edition = release_edition(&release).unwrap();
        assert_eq!(edition.country.as_deref(), Some("France"));
        assert_eq!(edition.label.as_deref(), Some("Columbia"));
        assert_eq!(edition.catno, None);
        let marks = release_marks(&release).unwrap();
        assert_eq!(marks.barcode.as_deref(), Some("724384960650"));
        assert_eq!(marks.matrix, ["A1"]);
        assert_eq!(marks.released.as_deref(), Some("1972-05"));
        assert_eq!(
            release_marks(&json!({"released": 1972}))
                .unwrap()
                .released
                .as_deref(),
            Some("1972")
        );
        assert!(release_edition(&json!({"labels": ["x"]})).is_err());
        assert!(release_edition(&json!({"country": 3})).is_err());
    }
}
