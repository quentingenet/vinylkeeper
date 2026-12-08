//! The records of a collection. A work is a Discogs master: all its pressings (releases) are one
//! record. An album without a known master is a work of its own.

use time::OffsetDateTime;

/// The condition of a record or a cover. The ids are fixed in the code (VinylStateMapping), and
/// the vinyl_states table must hold exactly these.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VinylState {
    Mint,
    NearMint,
    VeryGoodPlus,
    VeryGood,
    GoodPlus,
    Good,
    Fair,
    Poor,
    NotDefined,
}

impl VinylState {
    /// None for an id the mapping does not know
    pub fn from_id(id: i32) -> Option<Self> {
        Some(match id {
            1 => Self::Mint,
            2 => Self::NearMint,
            3 => Self::VeryGoodPlus,
            4 => Self::VeryGood,
            5 => Self::GoodPlus,
            6 => Self::Good,
            7 => Self::Fair,
            8 => Self::Poor,
            9 => Self::NotDefined,
            _ => return None,
        })
    }

    /// The id of VinylStateMapping
    pub fn id(self) -> i32 {
        match self {
            Self::Mint => 1,
            Self::NearMint => 2,
            Self::VeryGoodPlus => 3,
            Self::VeryGood => 4,
            Self::GoodPlus => 5,
            Self::Good => 6,
            Self::Fair => 7,
            Self::Poor => 8,
            Self::NotDefined => 9,
        }
    }

    /// A value of VinylStateEnum, exactly
    pub fn parse(name: &str) -> Option<Self> {
        (1..=9)
            .filter_map(Self::from_id)
            .find(|state| state.as_str() == name)
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Mint => "mint",
            Self::NearMint => "near_mint",
            Self::VeryGoodPlus => "very_good_plus",
            Self::VeryGood => "very_good",
            Self::GoodPlus => "good_plus",
            Self::Good => "good",
            Self::Fair => "fair",
            Self::Poor => "poor",
            Self::NotDefined => "not_defined",
        }
    }
}

/// One physical copy of an album in a collection
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AlbumCopy {
    pub id: i32,
    pub state_record: Option<VinylState>,
    pub state_cover: Option<VinylState>,
    pub acquisition_month_year: Option<String>,
    pub created_at: OffsetDateTime,
    pub updated_at: OffsetDateTime,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExternalSource {
    pub id: i32,
    pub name: String,
}

/// An album as a collection holds it. The dates are those of its entry in the collection, or the
/// album's own when the entry has none.
#[derive(Debug, Clone, PartialEq)]
pub struct Pressing {
    pub id: i32,
    pub external_album_id: String,
    pub external_source: ExternalSource,
    pub title: Option<String>,
    pub image_url: Option<String>,
    pub created_at: OffsetDateTime,
    pub updated_at: OffsetDateTime,
    /// Oldest first
    pub copies: Vec<AlbumCopy>,
    pub external_master_id: Option<String>,
    /// The pressing of the release is stated as the owner's only once confirmed
    pub pressing_confirmed: bool,
    pub release_year: Option<i16>,
    pub country: Option<String>,
    pub label: Option<String>,
    pub catno: Option<String>,
    pub formats: Vec<String>,
}

impl Pressing {
    /// The response schema wants a numeric Discogs id (AlbumBase). Only ASCII digits are taken
    /// here, where Pydantic would also take other decimal digits: Discogs ids have none.
    pub fn has_numeric_external_id(&self) -> bool {
        is_numeric_external_id(&self.external_album_id)
    }
}

/// The Discogs id of an album as the response schema wants it (AlbumBase): ASCII digits
pub fn is_numeric_external_id(id: &str) -> bool {
    !id.is_empty() && id.bytes().all(|byte| byte.is_ascii_digit())
}

/// An artist as a collection lists it. The title is optional in the table but required by the
/// response.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CollectionArtist {
    pub id: i32,
    pub external_artist_id: String,
    pub title: Option<String>,
    pub image_url: Option<String>,
    pub external_source: ExternalSource,
    pub created_at: OffsetDateTime,
    pub updated_at: OffsetDateTime,
}

/// One work of a collection: its pressings, first added first
#[derive(Debug, Clone, PartialEq)]
pub struct Record {
    work_key: String,
    pressings: Vec<Pressing>,
}

impl Record {
    /// None without pressings: a record has at least one
    pub fn new(work_key: String, pressings: Vec<Pressing>) -> Option<Self> {
        (!pressings.is_empty()).then_some(Self {
            work_key,
            pressings,
        })
    }

    pub fn work_key(&self) -> &str {
        &self.work_key
    }

    pub fn pressings(&self) -> &[Pressing] {
        &self.pressings
    }

    /// The work key and the pressings
    pub fn into_parts(self) -> (String, Vec<Pressing>) {
        (self.work_key, self.pressings)
    }

    /// The first pressing added gives the title and the cover
    pub fn first(&self) -> &Pressing {
        &self.pressings[0]
    }

    pub fn copies_count(&self) -> usize {
        self.pressings
            .iter()
            .map(|pressing| pressing.copies.len())
            .sum()
    }

    /// When the first pressing was added
    pub fn created_at(&self) -> OffsetDateTime {
        self.dates().min().unwrap_or(self.first().created_at)
    }

    /// When the last pressing was added
    pub fn updated_at(&self) -> OffsetDateTime {
        self.dates().max().unwrap_or(self.first().created_at)
    }

    fn dates(&self) -> impl Iterator<Item = OffsetDateTime> + '_ {
        self.pressings.iter().map(|pressing| pressing.created_at)
    }
}

/// A pressing of a searched work already in one of the member's collections, shown before they
/// add the release they searched for
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OwnedPressing {
    pub collection_id: i32,
    pub collection_name: String,
    pub album_id: i32,
    pub external_album_id: String,
    pub title: Option<String>,
    /// The very release searched for, not another pressing of its master
    pub same_release: bool,
    pub pressing_confirmed: bool,
    pub copies_count: i64,
    pub release_year: Option<i16>,
    pub country: Option<String>,
    pub label: Option<String>,
    pub catno: Option<String>,
    pub formats: Vec<String>,
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    fn pressing(id: i32, external_album_id: &str, added: &str, copies: usize) -> Pressing {
        let at = OffsetDateTime::parse(added, &time::format_description::well_known::Rfc3339)
            .unwrap_or(OffsetDateTime::UNIX_EPOCH);
        Pressing {
            id,
            external_album_id: external_album_id.to_owned(),
            external_source: ExternalSource {
                id: 1,
                name: "discogs".to_owned(),
            },
            title: Some(format!("Album {id}")),
            image_url: None,
            created_at: at,
            updated_at: at,
            copies: (0..copies)
                .map(|n| AlbumCopy {
                    id: n as i32 + 1,
                    state_record: None,
                    state_cover: None,
                    acquisition_month_year: None,
                    created_at: at,
                    updated_at: at,
                })
                .collect(),
            external_master_id: Some("m1".to_owned()),
            pressing_confirmed: false,
            release_year: None,
            country: None,
            label: None,
            catno: None,
            formats: Vec::new(),
        }
    }

    #[test]
    fn a_record_spans_its_pressings() {
        assert!(Record::new("m1".to_owned(), Vec::new()).is_none());
        let pressings = vec![
            pressing(2, "20", "2026-02-03T00:00:00Z", 2),
            pressing(1, "10", "2026-02-01T00:00:00Z", 1),
        ];
        let record = Record::new("m1".to_owned(), pressings).unwrap();
        assert_eq!(record.first().id, 2);
        assert_eq!(record.copies_count(), 3);
        assert_eq!(
            crate::text::python_isoformat(&record.created_at()),
            "2026-02-01T00:00:00+00:00"
        );
        assert_eq!(
            crate::text::python_isoformat(&record.updated_at()),
            "2026-02-03T00:00:00+00:00"
        );
    }

    #[test]
    fn states_and_ids_follow_the_mapping() {
        assert_eq!(VinylState::from_id(1).map(VinylState::as_str), Some("mint"));
        assert_eq!(
            VinylState::from_id(9).map(VinylState::as_str),
            Some("not_defined")
        );
        assert_eq!(VinylState::from_id(0), None);
        assert_eq!(VinylState::from_id(10), None);
        assert!(pressing(1, "1001", "", 0).has_numeric_external_id());
        for refused in ["", "r15", "12a", "١٢"] {
            assert!(!pressing(1, refused, "", 0).has_numeric_external_id());
        }
    }
}
