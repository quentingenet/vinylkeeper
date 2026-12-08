//! The two file formats of the exports. CSV as app/utils/csv_export.py writes it; ODS with the
//! cells of odfpy (decision Q6: the cell contents are the contract, not the bytes of the archive).

use std::io::Write;

use axum::http::header::{CONTENT_DISPOSITION, CONTENT_TYPE};
use axum::http::{HeaderValue, StatusCode};
use axum::response::{IntoResponse, Response};
use vinylkeeper_domain::exports::Export;
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipWriter};

const ODS_MEDIA_TYPE: &str = "application/vnd.oasis.opendocument.spreadsheet";

/// A cell that starts with one of them is read as a formula by Excel, LibreOffice or Google
/// Sheets
const FORMULA_TRIGGERS: [char; 6] = ['=', '+', '-', '@', '\t', '\r'];

const NAMESPACES: &str = concat!(
    r#"xmlns:office="urn:oasis:names:tc:opendocument:xmlns:office:1.0" "#,
    r#"xmlns:text="urn:oasis:names:tc:opendocument:xmlns:text:1.0" "#,
    r#"xmlns:style="urn:oasis:names:tc:opendocument:xmlns:style:1.0" "#,
    r#"xmlns:fo="urn:oasis:names:tc:opendocument:xmlns:xsl-fo-compatible:1.0" "#,
    r#"xmlns:table="urn:oasis:names:tc:opendocument:xmlns:table:1.0" "#,
    r#"office:version="1.2""#,
);

const STYLES_XML: &str = concat!(
    "<?xml version='1.0' encoding='UTF-8'?>\n",
    r#"<office:document-styles xmlns:office="urn:oasis:names:tc:opendocument:xmlns:office:1.0" "#,
    r#"xmlns:style="urn:oasis:names:tc:opendocument:xmlns:style:1.0" "#,
    r#"xmlns:fo="urn:oasis:names:tc:opendocument:xmlns:xsl-fo-compatible:1.0" office:version="1.2">"#,
    r#"<office:styles><style:style style:name="HeaderStyle" style:family="paragraph">"#,
    r#"<style:text-properties fo:font-weight="bold"/></style:style></office:styles>"#,
    "</office:document-styles>",
);

const MANIFEST_XML: &str = concat!(
    "<?xml version='1.0' encoding='UTF-8'?>\n",
    r#"<manifest:manifest xmlns:manifest="urn:oasis:names:tc:opendocument:xmlns:manifest:1.0" "#,
    r#"manifest:version="1.2">"#,
    r#"<manifest:file-entry manifest:full-path="/" manifest:version="1.2" "#,
    r#"manifest:media-type="application/vnd.oasis.opendocument.spreadsheet"/>"#,
    r#"<manifest:file-entry manifest:full-path="styles.xml" manifest:media-type="text/xml"/>"#,
    r#"<manifest:file-entry manifest:full-path="content.xml" manifest:media-type="text/xml"/>"#,
    "</manifest:manifest>",
);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FileFormat {
    Csv,
    Ods,
}

impl FileFormat {
    pub fn name(self) -> &'static str {
        match self {
            Self::Csv => "csv",
            Self::Ods => "ods",
        }
    }
}

/// The export as a download. Starlette writes headers in latin-1: a file name with a character
/// beyond it fails, a bare 500 in Python as well.
pub fn download(
    export: &Export,
    format: FileFormat,
    day: time::Date,
) -> Result<Response, std::io::Error> {
    let (media_type, content) = match format {
        FileFormat::Csv => ("text/csv; charset=utf-8", csv(export)),
        FileFormat::Ods => (ODS_MEDIA_TYPE, ods(export)?),
    };
    let disposition = format!(
        r#"attachment; filename="{}""#,
        export.file_name(day, format.name())
    );
    let disposition =
        HeaderValue::from_bytes(&latin1(&disposition)?).map_err(std::io::Error::other)?;
    Ok((
        StatusCode::OK,
        [
            (CONTENT_TYPE, HeaderValue::from_static(media_type)),
            (CONTENT_DISPOSITION, disposition),
        ],
        content,
    )
        .into_response())
}

/// Semicolon separated, CRLF, quotes only where needed, and a BOM so that Excel reads UTF-8
fn csv(export: &Export) -> Vec<u8> {
    let mut out = String::from('\u{feff}');
    let headers = export.kind.columns().iter().copied();
    csv_line(&mut out, headers);
    for row in &export.rows {
        csv_line(&mut out, row.iter().map(String::as_str));
    }
    out.into_bytes()
}

fn csv_line<'a>(out: &mut String, fields: impl Iterator<Item = &'a str>) {
    for (index, field) in fields.enumerate() {
        if index > 0 {
            out.push(';');
        }
        // A title typed by a member ("=HYPERLINK(...)") stays text, not a formula that runs:
        // the apostrophe is the spreadsheets' own mark of a text cell (OWASP, CSV injection)
        let safe = if field.starts_with(FORMULA_TRIGGERS) {
            format!("'{field}")
        } else {
            field.to_owned()
        };
        if safe.contains([';', '"', '\r', '\n']) {
            out.push('"');
            out.push_str(&safe.replace('"', "\"\""));
            out.push('"');
        } else {
            out.push_str(&safe);
        }
    }
    out.push_str("\r\n");
}

/// One sheet: a bold header row, then every value as a text cell, untouched as odfpy writes it
fn ods(export: &Export) -> Result<Vec<u8>, std::io::Error> {
    let kind = export.kind;
    let mut content =
        format!("<?xml version='1.0' encoding='UTF-8'?>\n<office:document-content {NAMESPACES}>");
    content.push_str("<office:automatic-styles>");
    if let Some(width) = kind.column_width() {
        content.push_str(&format!(
            r#"<style:style style:name="ColStyle" style:family="table-column"><style:table-column-properties style:column-width="{width}"/></style:style>"#
        ));
    }
    content.push_str("</office:automatic-styles><office:body><office:spreadsheet>");
    content.push_str(&format!(
        r#"<table:table table:name="{}">"#,
        xml_text(kind.sheet_name())
    ));
    let column = if kind.column_width().is_some() {
        r#"<table:table-column table:style-name="ColStyle"/>"#
    } else {
        "<table:table-column/>"
    };
    content.push_str(&column.repeat(kind.columns().len()));
    ods_row(
        &mut content,
        kind.columns().iter().copied(),
        r#" text:style-name="HeaderStyle""#,
    );
    for row in &export.rows {
        ods_row(&mut content, row.iter().map(String::as_str), "");
    }
    content.push_str("</table:table></office:spreadsheet></office:body></office:document-content>");

    let mut archive = ZipWriter::new(std::io::Cursor::new(Vec::new()));
    // The mimetype comes first and stays uncompressed, so that a reader knows the file
    archive.start_file(
        "mimetype",
        SimpleFileOptions::default().compression_method(CompressionMethod::Stored),
    )?;
    archive.write_all(ODS_MEDIA_TYPE.as_bytes())?;
    let deflated = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
    for (name, text) in [
        ("styles.xml", STYLES_XML),
        ("content.xml", content.as_str()),
        ("META-INF/manifest.xml", MANIFEST_XML),
    ] {
        archive.start_file(name, deflated)?;
        archive.write_all(text.as_bytes())?;
    }
    Ok(archive.finish()?.into_inner())
}

fn ods_row<'a>(out: &mut String, values: impl Iterator<Item = &'a str>, paragraph: &str) {
    out.push_str("<table:table-row>");
    for value in values {
        out.push_str(&format!(
            "<table:table-cell><text:p{paragraph}>{}</text:p></table:table-cell>",
            xml_text(value)
        ));
    }
    out.push_str("</table:table-row>");
}

/// What odfpy writes of a text: the characters XML 1.0 forbids or discourages become U+FFFD,
/// then &, < and > are escaped
fn xml_text(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for c in value.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            c if is_unrepresentable(c) => out.push('\u{fffd}'),
            c => out.push(c),
        }
    }
    out
}

/// The ranges of odf.element: controls other than tab and line breaks, C1 controls but NEL, and
/// the last two code points of every plane
fn is_unrepresentable(c: char) -> bool {
    let code = u32::from(c);
    matches!(code, 0x00..=0x08 | 0x0B | 0x0C | 0x0E..=0x1F | 0x7F..=0x84 | 0x86..=0x9F)
        || code & 0xFFFE == 0xFFFE
}

/// The header encoded in latin-1, or the error Python gives for it
fn latin1(value: &str) -> Result<Vec<u8>, std::io::Error> {
    let chars: Vec<char> = value.chars().collect();
    let Some(start) = chars.iter().position(|&c| u32::from(c) > 0xFF) else {
        return Ok(chars.iter().map(|&c| c as u8).collect());
    };
    let end = chars[start..]
        .iter()
        .position(|&c| u32::from(c) <= 0xFF)
        .map_or(chars.len(), |length| start + length);
    let message = if end - start == 1 {
        format!(
            "'latin-1' codec can't encode character '{}' in position {start}: ordinal not in range(256)",
            escaped(chars[start])
        )
    } else {
        format!(
            "'latin-1' codec can't encode characters in position {start}-{}: ordinal not in range(256)",
            end - 1
        )
    };
    Err(std::io::Error::other(message))
}

/// How a UnicodeEncodeError names the character
fn escaped(c: char) -> String {
    let code = u32::from(c);
    if code <= 0xFFFF {
        format!("\\u{code:04x}")
    } else {
        format!("\\U{code:08x}")
    }
}

#[cfg(test)]
mod tests {
    use vinylkeeper_domain::exports::{Export, ExportedWish};

    use super::*;

    fn wishlist(title: &str) -> Export {
        Export::wishlist(
            "alice",
            &[ExportedWish {
                wish_id: 4,
                entity_type: Some("ALBUM".to_owned()),
                external_id: Some("1001".to_owned()),
                source: None,
                title: Some(title.to_owned()),
                image_url: None,
                added_at: None,
            }],
        )
    }

    #[test]
    fn a_csv_starts_with_the_bom_and_quotes_only_where_needed() {
        let text = String::from_utf8(csv(&wishlist("=SUM(A1); \"x\""))).unwrap();
        assert!(text.starts_with("\u{feff}wishlist_id;entity_type;"));
        assert!(text.ends_with("\r\n4;album;1001;;\"'=SUM(A1); \"\"x\"\"\";;\r\n"));
    }

    #[test]
    fn a_header_beyond_latin1_fails_as_in_python() {
        assert_eq!(latin1("é").unwrap(), [0xE9]);
        assert_eq!(
            latin1("ab\u{152}c").unwrap_err().to_string(),
            "'latin-1' codec can't encode character '\\u0152' in position 2: ordinal not in range(256)"
        );
        assert_eq!(
            latin1("a日本").unwrap_err().to_string(),
            "'latin-1' codec can't encode characters in position 1-2: ordinal not in range(256)"
        );
    }

    #[test]
    fn an_ods_cell_keeps_the_text_escaped() {
        let bytes = ods(&wishlist("Tom & \"Jerry\" <live>\u{1}")).unwrap();
        let mut archive = zip::ZipArchive::new(std::io::Cursor::new(bytes)).unwrap();
        assert_eq!(archive.by_index(0).unwrap().name().unwrap(), "mimetype");
        let mut content = String::new();
        std::io::Read::read_to_string(&mut archive.by_name("content.xml").unwrap(), &mut content)
            .unwrap();
        assert!(content.contains("<text:p>Tom &amp; \"Jerry\" &lt;live&gt;\u{fffd}</text:p>"));
        assert!(content.contains(r#"<table:table table:name="Wishlist">"#));
    }
}
