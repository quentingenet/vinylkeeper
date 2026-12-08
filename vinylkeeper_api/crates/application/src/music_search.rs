//! Discogs search and details for the add dialog (SearchService of
//! app/services/search_service.py). A single request each, never paced nor retried, as Python
//! does with the shared httpx client: a member waits for one answer, not for a backoff.

use serde_json::{Map, Value};
use vinylkeeper_domain::discogs::{
    EntityKind, IMAGE_HOST, clean_artist_name, is_vinyl_format, resize_to_medium, search_key_part,
};
use vinylkeeper_domain::discogs_markup::clean_discogs_markup;
use vinylkeeper_domain::text::{python_strip, quote_plus, url_hostname, url_netloc};
use vinylkeeper_domain::unicode::{is_decimal, is_digit};

use crate::discogs::DiscogsApi;
use crate::discogs_release::{Edition, Marks, format_values, release_edition, release_marks};
use crate::error::AppError;
use crate::loose::{
    Shape, first, get, items, no_attribute, optional_text, or_none, py_str, required_text,
    text_list, text_or_empty, unique,
};

/// 4 columns × 3 rows on desktop
pub const SEARCH_PAGE_SIZE: usize = 12;
/// Results past this page are never what people look for, and Discogs caps deep pagination
pub const SEARCH_MAX_PAGES: i64 = 50;
/// EAN-8 to GTIN-14: the lengths of the barcodes printed on records
const BARCODE_MIN_DIGITS: usize = 8;
const BARCODE_MAX_DIGITS: usize = 14;
const QUERY_MIN_LENGTH: usize = 2;
const QUERY_MAX_LENGTH: usize = 100;

/// SearchQuery, its page already within 1 and SEARCH_MAX_PAGES
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SearchRequest {
    pub query: String,
    pub is_artist: bool,
    pub page: i64,
    /// The query is the EAN or UPC of a release
    pub barcode: bool,
}

/// A search result (DiscogsData), with only the fields a search fills
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SearchHit {
    pub id: String,
    pub kind: Option<EntityKind>,
    /// The artist's name, for an artist
    pub name: Option<String>,
    /// "Artist - Title", for a release
    pub title: Option<String>,
    pub picture: Option<String>,
    pub picture_medium: Option<String>,
    /// The artist of a release, when the hit names one
    pub artist: Option<String>,
    pub year: Option<String>,
    pub country: Option<String>,
    pub label: Option<String>,
    pub catno: Option<String>,
    pub formats: Vec<String>,
    pub master_id: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SearchPage {
    pub items: Vec<SearchHit>,
    pub page: i64,
    pub total_pages: i64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ArtistMetadata {
    pub id: String,
    pub title: String,
    pub image_url: Option<String>,
    pub biography: String,
    pub genres: Vec<String>,
    pub country: Option<String>,
    pub external_url: Option<String>,
    pub members: Vec<String>,
    pub active_years: Option<String>,
    pub aliases: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Track {
    pub position: String,
    pub title: String,
    pub duration: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AlbumMetadata {
    pub id: String,
    pub title: String,
    pub artist: String,
    pub year: String,
    pub image_url: Option<String>,
    pub genres: Vec<String>,
    pub styles: Vec<String>,
    pub tracklist: Vec<Track>,
    pub edition: Edition,
    pub marks: Marks,
}

/// An artist or a release, as the metadata routes name them
#[derive(Debug, Clone, Copy)]
enum Resource {
    Artist,
    Album,
}

impl Resource {
    /// In messages and in the key of the details
    fn noun(self) -> &'static str {
        match self {
            Self::Artist => "artist",
            Self::Album => "album",
        }
    }

    /// In ResourceNotFoundError
    fn resource_type(self) -> &'static str {
        match self {
            Self::Artist => "Artist",
            Self::Album => "Album",
        }
    }

    fn path(self, id: &str) -> String {
        match self {
            Self::Artist => format!("/artists/{id}"),
            Self::Album => format!("/releases/{id}"),
        }
    }
}

pub struct MusicSearchService<A> {
    /// Counted as search
    search: A,
    /// Counted as metadata
    metadata: A,
}

impl<A: DiscogsApi> MusicSearchService<A> {
    pub fn new(search: A, metadata: A) -> Self {
        Self { search, metadata }
    }

    /// One page of results
    pub async fn search(&self, request: &SearchRequest) -> Result<SearchPage, AppError> {
        let (query, artist_entity) = checked_query(request)?;
        let mut params = vec![
            (if request.barcode { "barcode" } else { "q" }, query),
            (
                "type",
                if artist_entity { "artist" } else { "release" }.to_owned(),
            ),
            ("per_page", SEARCH_PAGE_SIZE.to_string()),
            ("page", request.page.to_string()),
        ];
        if !artist_entity {
            // Filtered by Discogs so that every page is full of vinyls
            params.push(("format", "Vinyl".to_owned()));
        }
        let query: Vec<String> = params
            .iter()
            .map(|(key, value)| format!("{key}={}", quote_plus(value)))
            .collect();
        let path = format!("/database/search?{}", query.join("&"));
        let failed = || AppError::ExternalService {
            message: "Failed to search music".to_owned(),
            details: Map::new(),
        };
        let answer = match self.search.fetch(&path).await {
            Ok(answer) => answer,
            Err(error) => {
                tracing::error!("Discogs API error: {error}");
                tracing::error!("Search error: Failed to search Discogs");
                return Err(failed());
            }
        };
        if let Some(refusal) = &answer.refusal {
            tracing::error!("Discogs API error: {refusal}");
            tracing::error!("Search error: Failed to search Discogs");
            return Err(failed());
        }
        let page = answer
            .json()
            .map_err(|error| Shape(error.to_string()))
            .and_then(|data| results_page(&data, request, artist_entity));
        page.map_err(|error| {
            tracing::error!("Search error: {error}");
            failed()
        })
    }

    pub async fn artist(&self, artist_id: &str) -> Result<ArtistMetadata, AppError> {
        let data = self.resource(Resource::Artist, artist_id).await?;
        // Fetched and dropped, as Python does: only the call and its failure remain
        self.artist_releases(artist_id).await;
        artist_metadata(&data).map_err(AppError::unexpected)
    }

    pub async fn album(&self, album_id: &str) -> Result<AlbumMetadata, AppError> {
        let data = self.resource(Resource::Album, album_id).await?;
        album_metadata(&data).map_err(AppError::unexpected)
    }

    /// The payload of an artist or a release, refused when Discogs has none
    async fn resource(&self, resource: Resource, id: &str) -> Result<Value, AppError> {
        let noun = resource.noun();
        let id_key = format!("{noun}_id");
        // A Discogs id is digits only: anything else is a mistake of the client (400)
        if id.is_empty() || !id.chars().all(is_digit) {
            let mut details = Map::new();
            details.insert(id_key, Value::from(id));
            return Err(AppError::InvalidInputDetails {
                message: format!("{} ID must be numeric", resource.resource_type()),
                details,
            });
        }
        let not_found = || AppError::ResourceNotFoundByKey {
            resource: resource.resource_type(),
            key: id.to_owned(),
        };
        let failed = |details: Map<String, Value>| AppError::ExternalService {
            message: format!("Failed to fetch {noun} metadata"),
            details,
        };
        let id_details = || {
            let mut details = Map::new();
            details.insert(id_key.clone(), Value::from(id));
            details
        };
        let answer = match self.metadata.fetch(&resource.path(id)).await {
            Ok(answer) => answer,
            Err(error) => {
                tracing::error!("Unexpected error fetching {noun} metadata for ID {id}: {error}");
                return Err(failed(id_details()));
            }
        };
        if answer.refusal.is_some() {
            tracing::error!(
                "HTTP error fetching {noun} metadata for ID {id}: {} - {}",
                answer.status,
                answer.text()
            );
            if answer.status == 404 {
                return Err(not_found());
            }
            let mut details = id_details();
            details.insert("status_code".to_owned(), Value::from(answer.status));
            return Err(AppError::ExternalService {
                message: format!("Discogs API error: {}", answer.status),
                details,
            });
        }
        let data = match answer.json() {
            Ok(data) => data,
            Err(error) => {
                tracing::error!("Unexpected error fetching {noun} metadata for ID {id}: {error}");
                return Err(failed(id_details()));
            }
        };
        if !crate::loose::truthy(&data) {
            tracing::warn!("No data returned for {noun} ID: {id}");
            return Err(not_found());
        }
        Ok(data)
    }

    async fn artist_releases(&self, artist_id: &str) {
        let outcome = match self
            .metadata
            .fetch(&format!("/artists/{artist_id}/releases"))
            .await
        {
            Err(error) => Err(error.to_string()),
            Ok(answer) => match &answer.refusal {
                Some(refusal) => Err(refusal.clone()),
                None => answer.json().map(drop).map_err(|error| error.to_string()),
            },
        };
        if let Err(error) = outcome {
            tracing::warn!("Failed to fetch artist releases for ID {artist_id}: {error}");
        }
    }
}

/// The stripped query and whether artists are searched, or the refusal of Python
fn checked_query(request: &SearchRequest) -> Result<(String, bool), AppError> {
    let query = python_strip(&request.query);
    if request.barcode {
        // Scanners and typing add spaces or dashes: only the digits of an EAN/UPC are kept
        let digits: String = query.chars().filter(|&c| is_decimal(c)).collect();
        if !(BARCODE_MIN_DIGITS..=BARCODE_MAX_DIGITS).contains(&digits.chars().count()) {
            let mut details = Map::new();
            details.insert("min_length".to_owned(), Value::from(BARCODE_MIN_DIGITS));
            details.insert("max_length".to_owned(), Value::from(BARCODE_MAX_DIGITS));
            return Err(AppError::InvalidInputDetails {
                message: format!(
                    "A barcode has {BARCODE_MIN_DIGITS} to {BARCODE_MAX_DIGITS} digits"
                ),
                details,
            });
        }
        return Ok((digits, false));
    }
    let length = query.chars().count();
    let refusal = if length < QUERY_MIN_LENGTH {
        Some(("at least", "min_length", QUERY_MIN_LENGTH))
    } else if length > QUERY_MAX_LENGTH {
        Some(("at most", "max_length", QUERY_MAX_LENGTH))
    } else {
        None
    };
    if let Some((bound, key, limit)) = refusal {
        let mut details = Map::new();
        details.insert("query".to_owned(), Value::from(query));
        details.insert(key.to_owned(), Value::from(limit));
        return Err(AppError::InvalidInputDetails {
            message: format!("Search query must be {bound} {limit} characters long"),
            details,
        });
    }
    Ok((query.to_owned(), request.is_artist))
}

/// The page of results of a search payload. A hit Python cannot read is skipped with a warning.
fn results_page(
    data: &Value,
    request: &SearchRequest,
    artist_entity: bool,
) -> Result<SearchPage, Shape> {
    let hits: Vec<Value> = match or_none(get(data, "results")?) {
        None => Vec::new(),
        Some(value @ (Value::Array(_) | Value::String(_))) => items(value)?,
        Some(other) => {
            return Err(Shape(format!(
                "'{}' object is not subscriptable",
                crate::loose::type_name(other)
            )));
        }
    };
    let total_pages = total_pages(data)?;
    let mut found = Vec::new();
    let mut seen_keys: Vec<Vec<String>> = Vec::new();
    for hit in hits.iter().take(SEARCH_PAGE_SIZE) {
        match read_hit(hit, request, artist_entity, &mut seen_keys) {
            Ok(Some(hit)) => found.push(hit),
            Ok(None) => {}
            Err(error) => tracing::warn!("Failed to parse search result: {error}"),
        }
    }
    Ok(SearchPage {
        items: found,
        page: request.page,
        total_pages,
    })
}

/// `min(response.get("pagination", {}).get("pages") or 1, SEARCH_MAX_PAGES)`, read as an int
fn total_pages(data: &Value) -> Result<i64, Shape> {
    let Some(pagination) = get(data, "pagination")? else {
        return Ok(1);
    };
    match or_none(get(pagination, "pages")?) {
        None | Some(Value::Bool(true)) => Ok(1),
        Some(Value::Number(number)) => match number.as_i64() {
            Some(pages) => Ok(pages.min(SEARCH_MAX_PAGES)),
            None => {
                let pages = number.as_f64().unwrap_or(f64::INFINITY);
                if pages >= SEARCH_MAX_PAGES as f64 {
                    Ok(SEARCH_MAX_PAGES)
                } else if pages.fract() == 0.0 {
                    Ok(pages as i64)
                } else {
                    Err(Shape(
                        "Input should be a valid integer, got a number with a fractional part"
                            .to_owned(),
                    ))
                }
            }
        },
        Some(other) => Err(Shape(format!(
            "'<' not supported between instances of 'int' and '{}'",
            crate::loose::type_name(other)
        ))),
    }
}

/// One hit of the page, None when it is no vinyl or an edition already listed
fn read_hit(
    hit: &Value,
    request: &SearchRequest,
    artist_entity: bool,
    seen_keys: &mut Vec<Vec<String>>,
) -> Result<Option<SearchHit>, Shape> {
    let mut found = new_hit(hit, artist_entity)?;
    if !request.is_artist && !has_vinyl_format(hit)? {
        return Ok(None);
    }
    let key = release_key(hit)?;
    if !request.is_artist && seen_keys.contains(&key) {
        return Ok(None);
    }
    seen_keys.push(key);
    // Search hits already carry the primary image: no extra call per result
    let image = hit_image(get(hit, "cover_image")?)?;
    found.picture = Some(match &image {
        Some(image) => image.clone(),
        None => hit_image(get(hit, "thumb")?)?.unwrap_or_default(),
    });
    found.picture_medium = image.as_deref().map(resize_to_medium);
    Ok(Some(found))
}

/// SearchService._create_discogs_data
fn new_hit(hit: &Value, artist_entity: bool) -> Result<SearchHit, Shape> {
    let id = get(hit, "id")?.map_or_else(|| "None".to_owned(), py_str);
    let title = or_none(get(hit, "title")?);
    if artist_entity {
        return Ok(SearchHit {
            id,
            kind: Some(EntityKind::Artist),
            name: Some(clean_artist_name(&text_or_empty(title, "strip")?)),
            ..SearchHit::default()
        });
    }
    let label = or_none(get(hit, "label")?).map(first).transpose()?;
    let artist = or_none(get(hit, "artist")?)
        .map(required_text)
        .transpose()?;
    Ok(SearchHit {
        id,
        kind: Some(EntityKind::Album),
        title: Some(title.map_or(Ok(String::new()), required_text)?),
        year: or_none(get(hit, "year")?).map(py_str),
        country: optional_text(or_none(get(hit, "country")?))?,
        label: optional_text(label.as_ref())?,
        catno: optional_text(or_none(get(hit, "catno")?))?,
        formats: text_list(&Value::Array(hit_formats(hit)?))?,
        // Discogs sends 0 for releases without a master
        master_id: or_none(get(hit, "master_id")?).map(py_str),
        artist,
        ..SearchHit::default()
    })
}

/// Detailed formats when the hit has them, else the flat list without "Vinyl"
fn hit_formats(hit: &Value) -> Result<Vec<Value>, Shape> {
    if let Some(formats) = or_none(get(hit, "formats")?) {
        return Ok(format_values(Some(formats))?
            .into_iter()
            .map(Value::from)
            .collect());
    }
    let flat = match or_none(get(hit, "format")?) {
        Some(value) => items(value)?,
        None => Vec::new(),
    };
    unique(
        flat.into_iter()
            .filter(|format| format != "Vinyl")
            .collect(),
    )
}

fn has_vinyl_format(hit: &Value) -> Result<bool, Shape> {
    let formats = match or_none(get(hit, "format")?) {
        Some(value) => items(value)?,
        None => Vec::new(),
    };
    let lowered = formats
        .iter()
        .map(|format| match format {
            Value::String(text) => Ok(text.to_lowercase()),
            other => Err(no_attribute(other, "lower")),
        })
        .collect::<Result<Vec<_>, _>>()?;
    Ok(is_vinyl_format(&lowered))
}

/// Same album and same visible edition: different pressings stay apart, a 180 g one too
fn release_key(hit: &Value) -> Result<Vec<String>, Shape> {
    let normalize = |value: Option<&Value>| match or_none(value) {
        None => Ok(String::new()),
        Some(Value::String(text)) => Ok(search_key_part(text)),
        Some(other) => Err(no_attribute(other, "lower")),
    };
    let label = or_none(get(hit, "label")?).map(first).transpose()?;
    let mut key = vec![
        normalize(get(hit, "title")?)?,
        normalize(get(hit, "artist")?)?,
        or_none(get(hit, "year")?).map(py_str).unwrap_or_default(),
        normalize(get(hit, "country")?)?,
        normalize(label.as_ref())?,
        normalize(get(hit, "catno")?)?,
    ];
    for format in hit_formats(hit)? {
        key.push(normalize(Some(&format))?);
    }
    Ok(key)
}

/// A real Discogs image, or None: search hits use a spacer.gif placeholder when there is none
fn hit_image(url: Option<&Value>) -> Result<Option<String>, Shape> {
    match or_none(url) {
        None => Ok(None),
        Some(Value::String(url)) => {
            let host = url_netloc(url).and_then(|netloc| url_hostname(&netloc));
            Ok((host.as_deref() == Some(IMAGE_HOST)).then(|| url.clone()))
        }
        Some(other) => Err(no_attribute(other, "decode")),
    }
}

/// `data.get("images", [{}])[0].get("uri", "") if data.get("images") else ""`
fn first_image(data: &Value) -> Result<Option<String>, Shape> {
    match or_none(get(data, "images")?) {
        None => Ok(Some(String::new())),
        Some(images) => {
            let image = first(images)?;
            match get(&image, "uri")? {
                None => Ok(Some(String::new())),
                Some(uri) => optional_text(Some(uri)),
            }
        }
    }
}

/// `d.get(key, "")` into an Optional[str] field
fn text_or_blank(data: &Value, key: &str) -> Result<Option<String>, Shape> {
    match get(data, key)? {
        None => Ok(Some(String::new())),
        Some(value) => optional_text(Some(value)),
    }
}

/// `d.get(key, [])` into a List[str] field
fn list_or_empty(data: &Value, key: &str) -> Result<Vec<String>, Shape> {
    get(data, key)?.map_or(Ok(Vec::new()), text_list)
}

/// `[member.get("name", "") for member in data.get(key, [])]` into a List[str] field
fn names(data: &Value, key: &str) -> Result<Vec<String>, Shape> {
    let Some(entries) = get(data, key)? else {
        return Ok(Vec::new());
    };
    items(entries)?
        .iter()
        .map(|entry| get(entry, "name")?.map_or(Ok(String::new()), required_text))
        .collect()
}

fn artist_metadata(data: &Value) -> Result<ArtistMetadata, Shape> {
    Ok(ArtistMetadata {
        id: get(data, "id")?.map_or_else(String::new, py_str),
        title: clean_artist_name(&text_or_empty(get(data, "name")?, "strip")?),
        image_url: first_image(data)?,
        external_url: text_or_blank(data, "uri")?,
        biography: clean_discogs_markup(&text_or_empty(get(data, "profile")?, "sub")?),
        genres: list_or_empty(data, "genres")?,
        country: text_or_blank(data, "country")?,
        members: names(data, "members")?,
        active_years: text_or_blank(data, "active_years")?,
        aliases: names(data, "aliases")?,
    })
}

fn album_metadata(data: &Value) -> Result<AlbumMetadata, Shape> {
    let mut tracklist = Vec::new();
    if let Some(tracks) = get(data, "tracklist")? {
        for track in items(tracks)? {
            match read_track(&track) {
                Ok(track) => tracklist.push(track),
                Err(error) => tracing::warn!("Failed to parse track: {error}"),
            }
        }
    }
    let artist = match or_none(get(data, "artists")?) {
        Some(artists) => {
            let first_artist = first(artists)?;
            clean_artist_name(&text_or_empty(get(&first_artist, "name")?, "strip")?)
        }
        None => String::new(),
    };
    Ok(AlbumMetadata {
        id: get(data, "id")?.map_or_else(String::new, py_str),
        title: get(data, "title")?.map_or(Ok(String::new()), required_text)?,
        artist,
        year: get(data, "year")?.map_or_else(String::new, py_str),
        image_url: first_image(data)?,
        genres: list_or_empty(data, "genres")?,
        styles: list_or_empty(data, "styles")?,
        tracklist,
        edition: release_edition(data)?,
        marks: release_marks(data)?,
    })
}

fn read_track(track: &Value) -> Result<Track, Shape> {
    let field = |key: &str| get(track, key)?.map_or(Ok(String::new()), required_text);
    Ok(Track {
        position: field("position")?,
        title: field("title")?,
        duration: field("duration")?,
    })
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;

    use serde_json::json;

    use super::*;
    use crate::discogs::{DiscogsAnswer, DiscogsError};

    /// Answers by path, and the paths asked
    struct Script {
        answers: Vec<(&'static str, u16, &'static str)>,
        asked: Mutex<Vec<String>>,
    }

    impl Script {
        fn new(answers: Vec<(&'static str, u16, &'static str)>) -> Self {
            Self {
                answers,
                asked: Mutex::new(Vec::new()),
            }
        }
    }

    impl DiscogsApi for &Script {
        async fn get(&self, _: &str) -> Result<Option<Value>, DiscogsError> {
            unreachable!("the search never paces its calls")
        }

        async fn fetch(&self, path: &str) -> Result<DiscogsAnswer, DiscogsError> {
            self.asked.lock().unwrap().push(path.to_owned());
            let (_, status, body) = self
                .answers
                .iter()
                .find(|(prefix, _, _)| path.starts_with(prefix))
                .ok_or_else(|| DiscogsError::Unavailable("connection refused".to_owned()))?;
            Ok(DiscogsAnswer {
                status: *status,
                body: body.as_bytes().to_vec(),
                refusal: (!(200..300).contains(status)).then(|| format!("{status}")),
            })
        }
    }

    fn request(query: &str) -> SearchRequest {
        SearchRequest {
            query: query.to_owned(),
            is_artist: false,
            page: 1,
            barcode: false,
        }
    }

    #[tokio::test]
    async fn a_page_keeps_vinyls_once_per_edition() {
        let page = r#"{"pagination": {"pages": 80}, "results": [
            {"id": 1, "title": "Daft Punk - Discovery", "format": ["Vinyl", "LP"], "year": "2001",
             "label": ["Virgin", "EMI"], "cover_image": "https://i.discogs.com/a/h:150/w:150/x.jpg",
             "master_id": 0},
            {"id": 2, "title": "Daft Punk - Discovery!", "format": ["Vinyl", "LP"], "year": "2001",
             "label": ["Virgin"], "thumb": "https://spacer.discogs.com/spacer.gif"},
            {"id": 3, "title": "Daft Punk - Discovery", "format": ["CD"]},
            {"id": 4, "title": 5, "format": ["LP"]},
            "junk"
        ]}"#;
        let script = Script::new(vec![("/database/search", 200, page)]);
        let service = MusicSearchService::new(&script, &script);
        let found = service.search(&request(" daft punk ")).await.unwrap();
        assert_eq!(found.total_pages, 50);
        assert_eq!(found.items.len(), 1);
        let hit = &found.items[0];
        assert_eq!(hit.title.as_deref(), Some("Daft Punk - Discovery"));
        assert_eq!(hit.formats, ["LP"]);
        assert_eq!(hit.label.as_deref(), Some("Virgin"));
        assert_eq!(hit.master_id, None);
        assert_eq!(
            hit.picture_medium.as_deref(),
            Some("https://i.discogs.com/a/h:300/w:300/x.jpg")
        );
        assert_eq!(
            script.asked.lock().unwrap()[0],
            "/database/search?q=daft+punk&type=release&per_page=12&page=1&format=Vinyl"
        );
    }

    #[tokio::test]
    async fn queries_and_barcodes_are_checked_first() {
        let script = Script::new(Vec::new());
        let service = MusicSearchService::new(&script, &script);
        let short = service.search(&request(" a ")).await.unwrap_err();
        assert_eq!(
            short.to_string(),
            "Search query must be at least 2 characters long"
        );
        let barcode = SearchRequest {
            barcode: true,
            ..request("0724-384")
        };
        assert_eq!(
            service.search(&barcode).await.unwrap_err().to_string(),
            "A barcode has 8 to 14 digits"
        );
        assert!(script.asked.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn a_failing_search_is_an_external_error() {
        let script = Script::new(vec![("/database/search", 502, "")]);
        let service = MusicSearchService::new(&script, &script);
        let error = service.search(&request("daft punk")).await.unwrap_err();
        assert!(
            matches!(error, AppError::ExternalService { ref message, .. } if message == "Failed to search music")
        );
    }

    #[tokio::test]
    async fn an_artist_is_read_and_its_releases_asked_for() {
        let artist = r#"{"id": 1, "name": "Wings (2)", "profile": "Band of [a=Paul McCartney]",
            "members": [{"name": "Denny Laine"}], "images": [{"uri": "https://i.discogs.com/w.jpg"}]}"#;
        let script = Script::new(vec![
            ("/artists/1/releases", 500, ""),
            ("/artists/1", 200, artist),
        ]);
        let service = MusicSearchService::new(&script, &script);
        let found = service.artist("1").await.unwrap();
        assert_eq!(found.title, "Wings");
        assert_eq!(found.biography, "Band of Paul McCartney");
        assert_eq!(found.members, ["Denny Laine"]);
        assert_eq!(found.external_url.as_deref(), Some(""));
        assert_eq!(script.asked.lock().unwrap().len(), 2);
    }

    #[tokio::test]
    async fn metadata_refusals_follow_python() {
        let script = Script::new(vec![
            ("/artists/404", 404, "{}"),
            ("/artists/500", 500, ""),
            ("/artists/3", 200, "{}"),
            ("/releases/5", 200, r#"{"title": null}"#),
        ]);
        let service = MusicSearchService::new(&script, &script);
        assert!(matches!(
            service.artist("x1").await,
            Err(AppError::InvalidInputDetails { .. })
        ));
        assert!(matches!(
            service.artist("404").await,
            Err(AppError::ResourceNotFoundByKey {
                resource: "Artist",
                ..
            })
        ));
        let failing = service.artist("500").await.unwrap_err();
        assert_eq!(failing.to_string(), "Discogs API error: 500");
        assert!(matches!(
            service.artist("3").await,
            Err(AppError::ResourceNotFoundByKey { .. })
        ));
        assert!(matches!(
            service.album("5").await,
            Err(AppError::Unexpected(_))
        ));
        assert!(matches!(
            service.album("9").await,
            Err(AppError::ExternalService { .. })
        ));
    }

    #[test]
    fn an_album_is_read_like_python() {
        let release = json!({
            "id": 9, "title": "Ram", "year": 1971,
            "artists": [{"name": "Paul & Linda McCartney*"}],
            "tracklist": [{"position": "A1", "title": "Too Many People", "duration": "4:10"},
                          {"position": "A2", "title": null}, "x"],
            "labels": [{"name": "Apple Records", "catno": "PAS 10003"}],
            "formats": [{"name": "Vinyl", "qty": "1", "descriptions": ["LP"]}]
        });
        let album = album_metadata(&release).unwrap();
        assert_eq!(album.artist, "Paul & Linda McCartney");
        assert_eq!(album.year, "1971");
        assert_eq!(album.tracklist.len(), 1);
        assert_eq!(album.image_url.as_deref(), Some(""));
        assert_eq!(album.edition.catno.as_deref(), Some("PAS 10003"));
        assert_eq!(album.edition.formats, ["LP"]);
    }
}
