//! The spreadsheets a member downloads (app/services/export_service.py and
//! wishlist_export_service.py): their columns, one row of text per record, and the file name.

use time::{Date, OffsetDateTime};

use crate::records::VinylState;
use crate::text::python_isoformat;
use crate::unicode::is_alnum;

/// New columns go last, so that the sheets members already use keep working
const ALBUM_COLUMNS: &[&str] = &[
    "collection_id",
    "collection_name",
    "album_id",
    "external_album_id",
    "external_source",
    "artist_name",
    "album_title",
    "full_title",
    "state_record",
    "state_cover",
    "acquisition_month_year",
    "added_at",
    "updated_at",
    "image_url",
    "copy_number",
    "copies_count",
    "release_year",
    "country",
    "label",
    "catno",
    "formats",
    "pressing_confirmed",
    "external_master_id",
];

const ARTIST_COLUMNS: &[&str] = &[
    "collection_id",
    "collection_name",
    "artist_id",
    "external_artist_id",
    "external_source",
    "artist_name",
    "added_at",
    "updated_at",
    "image_url",
];

const WISH_COLUMNS: &[&str] = &[
    "wishlist_id",
    "entity_type",
    "external_id",
    "external_source",
    "title",
    "image_url",
    "added_at",
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExportKind {
    CollectionAlbums,
    CollectionArtists,
    Wishlist,
}

impl ExportKind {
    pub fn columns(self) -> &'static [&'static str] {
        match self {
            Self::CollectionAlbums => ALBUM_COLUMNS,
            Self::CollectionArtists => ARTIST_COLUMNS,
            Self::Wishlist => WISH_COLUMNS,
        }
    }

    /// The name of the export in the logs
    pub fn name(self) -> &'static str {
        match self {
            Self::CollectionAlbums => "collection_albums",
            Self::CollectionArtists => "collection_artists",
            Self::Wishlist => "wishlist",
        }
    }

    /// The name of the only sheet of the ODS file
    pub fn sheet_name(self) -> &'static str {
        match self {
            Self::CollectionAlbums => "Albums",
            Self::CollectionArtists => "Artists",
            Self::Wishlist => "Wishlist",
        }
    }

    /// The width given to every column of the ODS file; none for the wishlist
    pub fn column_width(self) -> Option<&'static str> {
        match self {
            Self::CollectionAlbums | Self::CollectionArtists => Some("3cm"),
            Self::Wishlist => None,
        }
    }

    fn file_suffix(self) -> &'static str {
        match self {
            Self::CollectionAlbums => "albums",
            Self::CollectionArtists => "artists",
            Self::Wishlist => "wishlist",
        }
    }
}

/// The collection an export is made of
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExportedCollection {
    pub id: i32,
    pub name: String,
}

/// One copy of an album: the condition belongs to each copy
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ExportedCopy {
    pub state_record: Option<i32>,
    pub state_cover: Option<i32>,
    pub acquisition_month_year: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExportedAlbum {
    pub album_id: i32,
    pub external_album_id: Option<String>,
    pub source: Option<String>,
    pub title: Option<String>,
    pub image_url: Option<String>,
    pub release_year: Option<i16>,
    pub country: Option<String>,
    pub label: Option<String>,
    pub catno: Option<String>,
    pub formats: Option<Vec<String>>,
    pub external_master_id: Option<String>,
    pub pressing_confirmed: bool,
    pub added_at: Option<OffsetDateTime>,
    pub updated_at: Option<OffsetDateTime>,
    /// Oldest first
    pub copies: Vec<ExportedCopy>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExportedArtist {
    pub artist_id: i32,
    pub external_artist_id: Option<String>,
    pub source: Option<String>,
    pub title: Option<String>,
    pub image_url: Option<String>,
    pub added_at: Option<OffsetDateTime>,
    pub updated_at: Option<OffsetDateTime>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExportedWish {
    pub wish_id: i32,
    /// As stored, ALBUM or ARTIST
    pub entity_type: Option<String>,
    pub external_id: Option<String>,
    pub source: Option<String>,
    pub title: Option<String>,
    pub image_url: Option<String>,
    pub added_at: Option<OffsetDateTime>,
}

/// A sheet ready to be written as CSV or ODS
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Export {
    pub kind: ExportKind,
    /// What the file name starts with: the collection and its id, or the member
    name_start: String,
    pub rows: Vec<Vec<String>>,
}

impl Export {
    /// One row per copy, an album without copies on one row
    pub fn collection_albums(collection: &ExportedCollection, albums: &[ExportedAlbum]) -> Self {
        let rows = albums
            .iter()
            .flat_map(|album| album_rows(collection, album))
            .collect();
        Self {
            kind: ExportKind::CollectionAlbums,
            name_start: collection_name_start(collection),
            rows,
        }
    }

    pub fn collection_artists(collection: &ExportedCollection, artists: &[ExportedArtist]) -> Self {
        let rows = artists
            .iter()
            .map(|artist| {
                vec![
                    collection.id.to_string(),
                    collection.name.clone(),
                    artist.artist_id.to_string(),
                    text(&artist.external_artist_id),
                    text(&artist.source),
                    text(&artist.title),
                    iso_datetime(artist.added_at),
                    iso_datetime(artist.updated_at),
                    text(&artist.image_url),
                ]
            })
            .collect();
        Self {
            kind: ExportKind::CollectionArtists,
            name_start: collection_name_start(collection),
            rows,
        }
    }

    pub fn wishlist(username: &str, wishes: &[ExportedWish]) -> Self {
        let rows = wishes
            .iter()
            .map(|wish| {
                vec![
                    wish.wish_id.to_string(),
                    wish.entity_type
                        .as_deref()
                        .map(str::to_lowercase)
                        .unwrap_or_default(),
                    text(&wish.external_id),
                    text(&wish.source),
                    text(&wish.title),
                    text(&wish.image_url),
                    iso_datetime(wish.added_at),
                ]
            })
            .collect();
        Self {
            kind: ExportKind::Wishlist,
            name_start: format!("wishlist_{}", file_name_part(username, "user")),
            rows,
        }
    }

    /// "Jazz_shelf_1_2026-12-07_albums.csv": the day is the UTC one, as Python takes it
    pub fn file_name(&self, day: Date, extension: &str) -> String {
        format!(
            "{}_{}_{}.{extension}",
            self.name_start,
            // Display of a Date is ISO 8601, as date.isoformat()
            day,
            self.kind.file_suffix()
        )
    }
}

fn collection_name_start(collection: &ExportedCollection) -> String {
    format!(
        "{}_{}",
        file_name_part(&collection.name, "collection"),
        collection.id
    )
}

fn album_rows(collection: &ExportedCollection, album: &ExportedAlbum) -> Vec<Vec<String>> {
    let (artist_name, album_title) = split_album_title(album.title.as_deref());
    let copies_count = album.copies.len().to_string();
    let no_copy = [ExportedCopy::default()];
    let copies = if album.copies.is_empty() {
        &no_copy[..]
    } else {
        &album.copies[..]
    };
    copies
        .iter()
        .enumerate()
        .map(|(index, copy)| {
            vec![
                collection.id.to_string(),
                collection.name.clone(),
                album.album_id.to_string(),
                text(&album.external_album_id),
                text(&album.source),
                artist_name.to_owned(),
                album_title.to_owned(),
                text(&album.title),
                state_name(copy.state_record),
                state_name(copy.state_cover),
                text(&copy.acquisition_month_year),
                iso_datetime(album.added_at),
                iso_datetime(album.updated_at),
                text(&album.image_url),
                (index + 1).to_string(),
                copies_count.clone(),
                album
                    .release_year
                    .filter(|year| *year != 0)
                    .map(|year| year.to_string())
                    .unwrap_or_default(),
                text(&album.country),
                text(&album.label),
                text(&album.catno),
                album.formats.as_deref().unwrap_or_default().join(", "),
                if album.pressing_confirmed {
                    "yes"
                } else {
                    "no"
                }
                .to_owned(),
                text(&album.external_master_id),
            ]
        })
        .collect()
}

/// "Miles Davis - Kind of Blue" gives the artist and the album; a title without the dash is all
/// album
fn split_album_title(title: Option<&str>) -> (&str, &str) {
    match title {
        None | Some("") => ("", ""),
        Some(title) => match title.split_once(" - ") {
            Some((artist, album)) => (artist.trim(), album.trim()),
            None => ("", title),
        },
    }
}

/// The text of a nullable column, empty for null like Python's `or ""`
fn text(value: &Option<String>) -> String {
    value.clone().unwrap_or_default()
}

/// The name of the condition, empty for none or for an id the mapping does not know
fn state_name(id: Option<i32>) -> String {
    id.and_then(VinylState::from_id)
        .map(|state| state.as_str().to_owned())
        .unwrap_or_default()
}

/// The timestamp as Python writes it, empty for none
fn iso_datetime(value: Option<OffsetDateTime>) -> String {
    value
        .map(|value| python_isoformat(&value))
        .unwrap_or_default()
}

/// Letters, digits, hyphens and underscores kept, anything else turned into an underscore, and
/// the underscores of both ends dropped
fn file_name_part(name: &str, fallback: &str) -> String {
    let name = if name.is_empty() { fallback } else { name };
    let part: String = name
        .chars()
        .map(|c| {
            if is_alnum(c) || c == '-' || c == '_' {
                c
            } else {
                '_'
            }
        })
        .collect();
    part.trim_matches('_').to_owned()
}

#[cfg(test)]
mod tests {

    use super::*;

    fn album(copies: Vec<ExportedCopy>) -> ExportedAlbum {
        ExportedAlbum {
            album_id: 7,
            external_album_id: Some("1001".to_owned()),
            source: Some("discogs".to_owned()),
            title: Some("Miles Davis - Kind of Blue".to_owned()),
            image_url: None,
            release_year: Some(0),
            country: None,
            label: None,
            catno: None,
            formats: Some(vec!["Vinyl".to_owned(), "LP".to_owned()]),
            external_master_id: None,
            pressing_confirmed: true,
            added_at: Some(time::macros::datetime!(2026-02-01 10:00:00 UTC)),
            updated_at: None,
            copies,
        }
    }

    fn shelf() -> ExportedCollection {
        ExportedCollection {
            id: 3,
            name: "Jazz shelf".to_owned(),
        }
    }

    #[test]
    fn an_album_without_copies_is_one_row_counting_none() {
        let export = Export::collection_albums(&shelf(), &[album(Vec::new())]);
        let row = &export.rows[0];
        assert_eq!(export.rows.len(), 1);
        assert_eq!(
            &row[5..8],
            ["Miles Davis", "Kind of Blue", "Miles Davis - Kind of Blue"]
        );
        assert_eq!(row[11], "2026-02-01T10:00:00+00:00");
        assert_eq!(&row[14..17], ["1", "0", ""]);
        assert_eq!(row[20], "Vinyl, LP");
        assert_eq!(row[21], "yes");
    }

    #[test]
    fn each_copy_has_its_row_and_condition() {
        let copies = vec![
            ExportedCopy {
                state_record: Some(2),
                state_cover: Some(0),
                acquisition_month_year: Some("2024-05".to_owned()),
            },
            ExportedCopy::default(),
        ];
        let export = Export::collection_albums(&shelf(), &[album(copies)]);
        assert_eq!(&export.rows[0][8..11], ["near_mint", "", "2024-05"]);
        assert_eq!(&export.rows[1][14..16], ["2", "2"]);
    }

    #[test]
    fn microseconds_are_written_only_when_there_are_some() {
        let at =
            time::macros::datetime!(2026-01-03 08:00:00 UTC) + time::Duration::milliseconds(500);
        assert_eq!(iso_datetime(Some(at)), "2026-01-03T08:00:00.500000+00:00");
    }

    #[test]
    fn a_file_name_keeps_letters_and_digits_of_any_script() {
        let collection = ExportedCollection {
            id: 12,
            name: "_Jazz & Soul² été!_".to_owned(),
        };
        let day = time::macros::date!(2026 - 12 - 07);
        assert_eq!(
            Export::collection_artists(&collection, &[]).file_name(day, "ods"),
            "Jazz___Soul²_été_12_2026-12-07_artists.ods"
        );
        assert_eq!(
            Export::wishlist("", &[]).file_name(day, "csv"),
            "wishlist_user_2026-12-07_wishlist.csv"
        );
    }

    #[test]
    fn a_title_without_dash_is_all_album() {
        assert_eq!(split_album_title(Some("Blue Train")), ("", "Blue Train"));
        assert_eq!(split_album_title(Some("A -  B - C")), ("A", "B - C"));
    }
}
