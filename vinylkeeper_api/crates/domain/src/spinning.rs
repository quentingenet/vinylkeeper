//! "Spinning now" (app/services/spinning_now_service.py): records to play picked in the member's
//! own collections by mood, era, genre and collection, and the counts the dashboard shows of them.

use std::fmt;

use crate::text::python_strip;

/// The values of MoodEnum
pub const MOODS: [&str; 17] = [
    "happy",
    "sad",
    "energetic",
    "calm",
    "nostalgic",
    "romantic",
    "mysterious",
    "uplifting",
    "melancholic",
    "powerful",
    "groovy",
    "aggressive",
    "dark",
    "dreamy",
    "spiritual",
    "laid_back",
    "rebellious",
];

const MAX_FILTER_VALUES: usize = 20;
const MAX_GENRE_CHARS: usize = 100;
const DECADES: std::ops::RangeInclusive<i64> = 1900..=2090;
pub const DEFAULT_LIMIT: i64 = 12;
const LIMITS: std::ops::RangeInclusive<i64> = 1..=50;

/// The pages of a shuffle stop there: far beyond every catalogue, and the offset stays small
pub const MAX_PAGE: i64 = 10_000;
const MAX_SEED_CHARS: usize = 32;

/// Where the records to play come from
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum SpinningScope {
    /// The member's own collections, the only scope before the community one: the default, so
    /// that the apps already installed keep their answers
    #[default]
    Mine,
    /// The public collections of every member, and the wishlists of the members who have one,
    /// as their profile already shows them. No owner is ever named. `hide_owned` leaves out
    /// the works the member already has in a collection.
    Community { hide_owned: bool },
}

impl SpinningScope {
    /// `scope=mine|community`, `mine` when absent; `hide_owned` only means something for the
    /// community. None for an unknown scope.
    pub fn from_query(scope: Option<&str>, hide_owned: bool) -> Option<Self> {
        match scope {
            None | Some("mine") => Some(Self::Mine),
            Some("community") => Some(Self::Community { hide_owned }),
            Some(_) => None,
        }
    }

    pub fn is_community(self) -> bool {
        matches!(self, Self::Community { .. })
    }

    pub fn hides_owned(self) -> bool {
        matches!(self, Self::Community { hide_owned: true })
    }
}

/// A shuffle the front pages through: the same seed gives the same order, so that a page never
/// repeats the records of another. A new shuffle is a new seed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Shuffle {
    seed: String,
    page: i64,
}

impl Shuffle {
    /// 1 to 32 ASCII letters or digits, and a page from 1 to MAX_PAGE; None otherwise
    pub fn new(seed: &str, page: i64) -> Option<Self> {
        let valid_seed = (1..=MAX_SEED_CHARS).contains(&seed.len())
            && seed.bytes().all(|byte| byte.is_ascii_alphanumeric());
        (valid_seed && (1..=MAX_PAGE).contains(&page)).then(|| Self {
            seed: seed.to_owned(),
            page,
        })
    }

    pub fn seed(&self) -> &str {
        &self.seed
    }

    /// The records before this page, for pages of `limit` records
    pub fn offset(&self, limit: i64) -> i64 {
        (self.page - 1) * limit
    }
}

/// Validated filters: any value matches within a category, categories combine with AND
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SpinningFilters {
    pub scope: SpinningScope,
    pub moods: Vec<String>,
    pub decades: Vec<i64>,
    pub genres: Vec<String>,
    /// Always empty for the community: the collections of others are never chosen from
    pub collection_ids: Vec<i64>,
}

/// Why the filters are refused: a 400 with code 3000, the details telling what
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FilterRefusal {
    TooMany { filter: &'static str, count: usize },
    UnknownMoods(Vec<String>),
    BadDecades(Vec<i64>),
    LongGenre,
    BadCollections(Vec<i64>),
    BadLimit(i64),
}

impl fmt::Display for FilterRefusal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::TooMany { filter, .. } => {
                write!(f, "Too many {filter} (max {MAX_FILTER_VALUES})")
            }
            Self::UnknownMoods(_) => f.write_str("Unknown mood"),
            Self::BadDecades(_) => {
                f.write_str("Eras must be decades between 1900 and 2090, e.g. 1970")
            }
            Self::LongGenre => write!(f, "Genre names are limited to {MAX_GENRE_CHARS} characters"),
            Self::BadCollections(_) => f.write_str("Collection ids must be positive"),
            Self::BadLimit(_) => write!(f, "Limit must be between 1 and {}", LIMITS.end()),
        }
    }
}

impl SpinningFilters {
    /// The values without repeats, in the order sent, checked in the order of Python
    pub fn validate(
        moods: Vec<String>,
        decades: Vec<i64>,
        genres: Vec<String>,
        collection_ids: Vec<i64>,
        limit: i64,
    ) -> Result<Self, FilterRefusal> {
        let genres = genres
            .iter()
            .map(|genre| python_strip(genre))
            .filter(|genre| !genre.is_empty())
            .map(str::to_owned)
            .collect();
        let filters = Self {
            scope: SpinningScope::Mine,
            moods: unique(moods),
            decades: unique(decades),
            genres: unique(genres),
            collection_ids: unique(collection_ids),
        };
        for (filter, count) in [
            ("moods", filters.moods.len()),
            ("eras", filters.decades.len()),
            ("genres", filters.genres.len()),
            ("collections", filters.collection_ids.len()),
        ] {
            if count > MAX_FILTER_VALUES {
                return Err(FilterRefusal::TooMany { filter, count });
            }
        }
        let mut unknown: Vec<String> = filters
            .moods
            .iter()
            .filter(|mood| !MOODS.contains(&mood.as_str()))
            .cloned()
            .collect();
        if !unknown.is_empty() {
            unknown.sort();
            return Err(FilterRefusal::UnknownMoods(unknown));
        }
        let bad_decades: Vec<i64> = filters
            .decades
            .iter()
            .copied()
            .filter(|decade| decade.rem_euclid(10) != 0 || !DECADES.contains(decade))
            .collect();
        if !bad_decades.is_empty() {
            return Err(FilterRefusal::BadDecades(bad_decades));
        }
        if filters
            .genres
            .iter()
            .any(|genre| genre.chars().count() > MAX_GENRE_CHARS)
        {
            return Err(FilterRefusal::LongGenre);
        }
        let bad_collections: Vec<i64> = filters
            .collection_ids
            .iter()
            .copied()
            .filter(|id| *id <= 0)
            .collect();
        if !bad_collections.is_empty() {
            return Err(FilterRefusal::BadCollections(bad_collections));
        }
        if !LIMITS.contains(&limit) {
            return Err(FilterRefusal::BadLimit(limit));
        }
        Ok(filters)
    }
}

impl SpinningFilters {
    /// The filters within that scope. The community has no collection to choose from: the ids
    /// sent are dropped, once checked like for the member's own.
    pub fn within(mut self, scope: SpinningScope) -> Self {
        if scope.is_community() {
            self.collection_ids.clear();
        }
        self.scope = scope;
        self
    }
}

/// dict.fromkeys: the first of each value, in order
fn unique<T: PartialEq>(values: Vec<T>) -> Vec<T> {
    let mut kept: Vec<T> = Vec::with_capacity(values.len());
    for value in values {
        if !kept.contains(&value) {
            kept.push(value);
        }
    }
    kept
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MoodCount {
    pub name: String,
    pub description: Option<String>,
    pub count: i64,
}

/// A decade, given by its first year
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EraCount {
    pub decade: i32,
    pub count: i64,
}

/// A genre, a country or a format
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LabelCount {
    pub label: String,
    pub count: i64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CollectionCount {
    pub id: i32,
    pub name: String,
    pub count: i64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CollectionRef {
    pub id: i32,
    pub name: String,
}

/// A record picked to play
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SpinningAlbum {
    pub id: i32,
    pub external_album_id: String,
    pub external_master_id: Option<String>,
    pub title: Option<String>,
    pub artist_name: Option<String>,
    pub image_url: Option<String>,
    pub original_year: Option<i16>,
    pub release_year: Option<i16>,
    pub genres: Option<Vec<String>>,
    pub styles: Option<Vec<String>>,
    pub moods: Vec<String>,
    /// The member's collections holding this pressing or another of its work
    pub collections: Vec<CollectionRef>,
}

impl SpinningAlbum {
    /// `original_year or release_year`: a year 0 counts as none
    pub fn year(&self) -> Option<i16> {
        self.original_year
            .filter(|year| *year != 0)
            .or(self.release_year)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn texts(values: &[&str]) -> Vec<String> {
        values.iter().map(|value| (*value).to_owned()).collect()
    }

    #[test]
    fn repeats_and_blank_genres_are_dropped() {
        let filters = SpinningFilters::validate(
            texts(&["dark", "happy", "dark"]),
            vec![1970, 1970],
            texts(&[" Jazz ", "  ", "Jazz"]),
            vec![3],
            12,
        )
        .unwrap();
        assert_eq!(filters.moods, ["dark", "happy"]);
        assert_eq!(filters.decades, [1970]);
        assert_eq!(filters.genres, ["Jazz"]);
    }

    #[test]
    fn the_refusals_come_in_the_order_of_python() {
        let refusal = |moods: &[&str], decades: Vec<i64>, limit| {
            SpinningFilters::validate(texts(moods), decades, Vec::new(), Vec::new(), limit)
                .unwrap_err()
        };
        assert_eq!(
            refusal(&["zen", "blue"], vec![1975], 0),
            FilterRefusal::UnknownMoods(texts(&["blue", "zen"]))
        );
        assert_eq!(
            refusal(&[], vec![1975, 1890, -10, 1970], 0),
            FilterRefusal::BadDecades(vec![1975, 1890, -10])
        );
        assert_eq!(refusal(&[], vec![], 51), FilterRefusal::BadLimit(51));
        let many: Vec<i64> = (1..=21).collect();
        assert_eq!(
            SpinningFilters::validate(Vec::new(), Vec::new(), Vec::new(), many, 0).unwrap_err(),
            FilterRefusal::TooMany {
                filter: "collections",
                count: 21
            }
        );
    }

    #[test]
    fn the_scope_is_mine_unless_the_community_is_asked() {
        assert_eq!(
            SpinningScope::from_query(None, true),
            Some(SpinningScope::Mine)
        );
        assert_eq!(
            SpinningScope::from_query(Some("mine"), true),
            Some(SpinningScope::Mine)
        );
        assert_eq!(
            SpinningScope::from_query(Some("community"), true),
            Some(SpinningScope::Community { hide_owned: true })
        );
        assert_eq!(SpinningScope::from_query(Some("Community"), false), None);
        assert_eq!(SpinningScope::from_query(Some(""), false), None);
        assert!(!SpinningScope::Mine.hides_owned());
        assert!(!SpinningScope::Community { hide_owned: false }.hides_owned());
    }

    #[test]
    fn the_community_drops_the_collections_chosen() {
        let filters =
            SpinningFilters::validate(Vec::new(), Vec::new(), Vec::new(), vec![2, 3], 12).unwrap();
        assert_eq!(filters.scope, SpinningScope::Mine);
        let mine = filters.clone().within(SpinningScope::Mine);
        assert_eq!(mine.collection_ids, [2, 3]);
        let community = filters.within(SpinningScope::Community { hide_owned: false });
        assert!(community.collection_ids.is_empty());
        assert!(community.scope.is_community());
    }

    #[test]
    fn a_shuffle_needs_a_short_plain_seed_and_a_page_in_range() {
        let shuffle = Shuffle::new("a1B2", 3).unwrap();
        assert_eq!(shuffle.seed(), "a1B2");
        assert_eq!(shuffle.offset(12), 24);
        assert_eq!(Shuffle::new("a1B2", 1).unwrap().offset(12), 0);
        assert!(Shuffle::new("", 1).is_none());
        assert!(Shuffle::new(&"x".repeat(33), 1).is_none());
        assert!(Shuffle::new("x".repeat(32).as_str(), MAX_PAGE).is_some());
        assert!(Shuffle::new("a b", 1).is_none());
        assert!(Shuffle::new("a'--", 1).is_none());
        assert!(Shuffle::new("é", 1).is_none());
        assert!(Shuffle::new("seed", 0).is_none());
        assert!(Shuffle::new("seed", MAX_PAGE + 1).is_none());
    }

    #[test]
    fn a_year_zero_falls_back_to_the_pressing() {
        let album = SpinningAlbum {
            id: 1,
            external_album_id: "1".to_owned(),
            external_master_id: None,
            title: None,
            artist_name: None,
            image_url: None,
            original_year: Some(0),
            release_year: Some(1976),
            genres: None,
            styles: None,
            moods: Vec::new(),
            collections: Vec::new(),
        };
        assert_eq!(album.year(), Some(1976));
    }
}
