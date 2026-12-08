//! Discogs enrichment of an album just added (enrich_album_in_background of
//! app/services/album_enrichment_service.py): genres, styles, years, master, artists, title and
//! cover from Discogs, then the rule moods, then the original year of the master. Run after the
//! response, a single attempt each: whatever fails leaves the album pending for the nightly job.

use std::collections::HashMap;
use std::future::Future;
use std::time::Duration;

use serde_json::Value;
use vinylkeeper_domain::discogs::{clean_artist_name, is_discogs_image};
use vinylkeeper_domain::discogs_usage::DiscogsSource;
use vinylkeeper_domain::moods::{MoodRules, compute_moods};
use vinylkeeper_domain::text::python_strip;

use crate::discogs::{ClientPace, DiscogsApi, DiscogsClients};
use crate::discogs_release::{Edition, release_edition};
use crate::error::AppError;
use crate::loose::{Shape, get, items, no_attribute, or_none, py_eq, text_or_empty, unique};

// Column sizes of the albums table
const TITLE_MAX_LENGTH: usize = 512;
pub(crate) const IMAGE_URL_MAX_LENGTH: usize = 1024;
const ARTIST_NAME_MAX_LENGTH: usize = 512;

/// A single attempt: a request never holds a worker on a backoff
const ENRICHMENT_PACE: ClientPace = ClientPace {
    source: DiscogsSource::Enrichment,
    max_attempts: 1,
    min_interval: Duration::from_millis(1050),
    timeout: Duration::from_secs(15),
};

/// Album columns from a Discogs /releases/{id} payload (parse_release)
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ReleaseValues {
    /// "Artist - Title", only when Discogs gives a title: the first member to add a release does
    /// not decide its title for everyone
    pub title: Option<String>,
    /// Only when Discogs has an image on its CDN
    pub image_url: Option<String>,
    pub external_master_id: Option<String>,
    pub release_year: Option<i32>,
    pub artist_name: Option<String>,
    pub genres: Vec<String>,
    pub styles: Vec<String>,
    /// Without a master, the year of the pressing is the best original year known
    pub original_year: Option<i32>,
    /// "pending_master" while the master year is to fetch, else "ok"
    pub status: &'static str,
    pub edition: Edition,
}

/// The Discogs tags of an enriched album
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct AlbumTags {
    pub styles: Vec<String>,
    pub genres: Vec<String>,
}

pub trait EnrichmentRepository: Send + Sync {
    /// The Discogs album of that release, when it was never enriched
    fn pending_release(
        &self,
        external_album_id: &str,
    ) -> impl Future<Output = Result<Option<i32>, AppError>> + Send;

    fn save_release(
        &self,
        album_id: i32,
        release: &ReleaseValues,
    ) -> impl Future<Output = Result<(), AppError>> + Send;

    /// Gone from Discogs: never asked again
    fn mark_not_found(&self, album_id: i32) -> impl Future<Output = Result<(), AppError>> + Send;

    /// The master of the album, while its year is still to fetch
    fn pending_master(
        &self,
        album_id: i32,
    ) -> impl Future<Output = Result<Option<String>, AppError>> + Send;

    /// The original year already fetched for another pressing of the master
    fn known_original_year(
        &self,
        external_master_id: &str,
    ) -> impl Future<Output = Result<Option<i32>, AppError>> + Send;

    /// Closes the master step of every pressing of the master, gives how many albums it closed
    fn save_master_year(
        &self,
        external_master_id: &str,
        original_year: Option<i32>,
    ) -> impl Future<Output = Result<u64, AppError>> + Send;

    fn mood_rules(&self) -> impl Future<Output = Result<MoodRules, AppError>> + Send;

    fn mood_ids(&self) -> impl Future<Output = Result<HashMap<String, i32>, AppError>> + Send;

    /// Styles and genres of the album once enriched (status ok or pending_master)
    fn enriched_tags(
        &self,
        album_id: i32,
    ) -> impl Future<Output = Result<Option<AlbumTags>, AppError>> + Send;

    /// Moods set by the LLM or a member, which rules never override
    fn has_curated_moods(
        &self,
        album_id: i32,
    ) -> impl Future<Output = Result<bool, AppError>> + Send;

    /// The rule moods of the album replaced, in one transaction
    fn replace_rule_moods(
        &self,
        album_id: i32,
        mood_ids: &[i32],
    ) -> impl Future<Output = Result<(), AppError>> + Send;
}

/// Why a background enrichment stopped: a database error, Discogs, or a payload Python cannot read
pub(crate) type Failure = Box<dyn std::error::Error + Send + Sync>;

pub struct EnrichmentService<R, C> {
    repository: R,
    clients: C,
    /// ALBUM_ENRICHMENT_ENABLED
    enabled: bool,
}

impl<R: EnrichmentRepository, C: DiscogsClients> EnrichmentService<R, C> {
    pub fn new(repository: R, clients: C, enabled: bool) -> Self {
        Self {
            repository,
            clients,
            enabled,
        }
    }

    /// Never fails: a failure is logged and the album stays pending
    pub async fn enrich_added_album(&self, external_album_id: &str) {
        if !self.enabled {
            return;
        }
        if let Err(error) = self.enrich(external_album_id).await {
            tracing::warn!("Background enrichment skipped for album {external_album_id}: {error}");
        }
    }

    async fn enrich(&self, external_album_id: &str) -> Result<(), Failure> {
        let Some(album_id) = self.repository.pending_release(external_album_id).await? else {
            return Ok(());
        };
        let client = self.clients.client(ENRICHMENT_PACE);
        let Some(data) = client
            .get(&format!("/releases/{external_album_id}"))
            .await?
        else {
            self.repository.mark_not_found(album_id).await?;
            return Ok(());
        };
        let release = parse_release(&data)?;
        self.repository.save_release(album_id, &release).await?;
        // Styles are known now: the rule moods come before the master call, which may fail
        self.assign_moods(album_id).await?;
        if let Some(master) = self.repository.pending_master(album_id).await? {
            let year = match self.repository.known_original_year(&master).await? {
                Some(year) => Some(year),
                None => match client.get(&format!("/masters/{master}")).await? {
                    Some(data) if crate::loose::truthy(&data) => year_or_none(get(&data, "year")?),
                    _ => None,
                },
            };
            self.repository.save_master_year(&master, year).await?;
        }
        Ok(())
    }

    /// MoodAssignmentService.assign for one album
    async fn assign_moods(&self, album_id: i32) -> Result<(), Failure> {
        let rules = self.repository.mood_rules().await?;
        let mood_ids = self.repository.mood_ids().await?;
        assign_rule_moods(&self.repository, album_id, &rules, &mood_ids).await?;
        Ok(())
    }
}

/// What the rules gave an album
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum MoodOutcome {
    /// Not enriched, or its moods were set by the LLM or a member
    Skipped,
    WithMoods,
    WithoutMoods,
}

/// The rule moods of one enriched album, replaced unless curated
pub(crate) async fn assign_rule_moods<R: EnrichmentRepository>(
    repository: &R,
    album_id: i32,
    rules: &MoodRules,
    mood_ids: &HashMap<String, i32>,
) -> Result<MoodOutcome, Failure> {
    let Some(AlbumTags { styles, genres }) = repository.enriched_tags(album_id).await? else {
        return Ok(MoodOutcome::Skipped);
    };
    if repository.has_curated_moods(album_id).await? {
        return Ok(MoodOutcome::Skipped);
    }
    let ids = rule_mood_ids(&styles, &genres, rules, mood_ids)?;
    repository.replace_rule_moods(album_id, &ids).await?;
    Ok(if ids.is_empty() {
        MoodOutcome::WithoutMoods
    } else {
        MoodOutcome::WithMoods
    })
}

/// The ids of the rule moods of an album; a mood missing from the moods table is the KeyError
/// of mood_ids[mood]
pub(crate) fn rule_mood_ids(
    styles: &[String],
    genres: &[String],
    rules: &MoodRules,
    mood_ids: &HashMap<String, i32>,
) -> Result<Vec<i32>, Shape> {
    compute_moods(styles, genres, rules)
        .iter()
        .map(|mood| {
            mood_ids
                .get(mood)
                .copied()
                .ok_or_else(|| Shape(format!("'{mood}'")))
        })
        .collect()
}

/// parse_release: the album columns of a release payload
pub fn parse_release(data: &Value) -> Result<ReleaseValues, Shape> {
    let artist_name = join_artist_credit(get(data, "artists")?)?
        .map(|credit| truncate(&credit, ARTIST_NAME_MAX_LENGTH))
        .filter(|name| !name.is_empty());
    let external_master_id = match get(data, "master_id")? {
        // isinstance(True, int): a bool passes, as in Python
        Some(Value::Bool(true)) => Some("True".to_owned()),
        Some(Value::Number(number))
            if !is_float(number) && number.as_f64().is_some_and(|n| n > 0.0) =>
        {
            Some(number.to_string())
        }
        _ => None,
    };
    let title = python_strip(&text_or_empty(get(data, "title")?, "strip")?).to_owned();
    let title = (!title.is_empty()).then(|| {
        let shown = match &artist_name {
            Some(artist) => format!("{artist} - {title}"),
            None => title,
        };
        truncate(&shown, TITLE_MAX_LENGTH)
    });
    let year = year_or_none(get(data, "year")?);
    Ok(ReleaseValues {
        title,
        image_url: primary_image(data)?,
        release_year: year,
        artist_name,
        genres: clean_tags(get(data, "genres")?)?,
        styles: clean_tags(get(data, "styles")?)?,
        original_year: if external_master_id.is_some() {
            None
        } else {
            year
        },
        status: if external_master_id.is_some() {
            "pending_master"
        } else {
            "ok"
        },
        external_master_id,
        edition: release_edition(data)?,
    })
}

fn is_float(number: &serde_json::Number) -> bool {
    number.to_string().contains(['.', 'e', 'E'])
}

fn truncate(text: &str, max: usize) -> String {
    text.chars().take(max).collect()
}

/// Discogs writes 0, or nothing, for an unknown year
pub(crate) fn year_or_none(value: Option<&Value>) -> Option<i32> {
    match value {
        Some(Value::Number(number)) if !is_float(number) => number
            .as_i64()
            .filter(|year| (1000..=2999).contains(year))
            .and_then(|year| i32::try_from(year).ok()),
        _ => None,
    }
}

/// Stripped non-blank texts, once each, in order; anything else left out
fn clean_tags(values: Option<&Value>) -> Result<Vec<String>, Shape> {
    let Some(values) = or_none(values) else {
        return Ok(Vec::new());
    };
    let kept = items(values)?
        .into_iter()
        .filter_map(|value| match value {
            Value::String(text) => {
                let stripped = python_strip(&text);
                (!stripped.is_empty()).then(|| Value::from(stripped))
            }
            _ => None,
        })
        .collect();
    Ok(unique(kept)?
        .into_iter()
        .filter_map(|value| value.as_str().map(str::to_owned))
        .collect())
}

/// The artists of a release as Discogs credits them: 'Billy Preston & Syreeta'. The `join` of
/// each artist links it to the next one.
fn join_artist_credit(artists: Option<&Value>) -> Result<Option<String>, Shape> {
    let Some(Value::Array(artists)) = artists else {
        return Ok(None);
    };
    let mut credit = String::new();
    let mut previous_join: Option<Value> = None;
    for artist in artists {
        let name = if artist.is_object() {
            clean_artist_name(&text_or_empty(get(artist, "name")?, "strip")?)
        } else {
            String::new()
        };
        if name.is_empty() {
            continue;
        }
        if !credit.is_empty() {
            let join = text_or_empty(previous_join.as_ref(), "strip")?;
            let join = python_strip(&join);
            if join.is_empty() || join == "," {
                credit.push_str(", ");
            } else {
                credit.push_str(&format!(" {join} "));
            }
        }
        credit.push_str(&name);
        previous_join = get(artist, "join")?.cloned();
    }
    Ok((!credit.is_empty()).then_some(credit))
}

/// The primary image of the release, else its first one, if served by the Discogs CDN
fn primary_image(data: &Value) -> Result<Option<String>, Shape> {
    let images: Vec<Value> = match or_none(get(data, "images")?) {
        Some(images) => items(images)?
            .into_iter()
            .filter(Value::is_object)
            .collect(),
        None => Vec::new(),
    };
    let mut primary = None;
    for image in &images {
        if get(image, "type")?.is_some_and(|kind| py_eq(kind, &Value::from("primary"))) {
            primary = Some(image);
            break;
        }
    }
    let Some(image) = primary.or(images.first()) else {
        return Ok(None);
    };
    match or_none(get(image, "uri")?) {
        None => Ok(None),
        Some(Value::String(uri)) => Ok((is_discogs_image(uri)
            && uri.chars().count() <= IMAGE_URL_MAX_LENGTH)
            .then(|| uri.clone())),
        Some(other) => Err(no_attribute(other, "decode")),
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    // Answers of parse_release to the same payloads
    #[test]
    fn a_release_gives_the_album_columns() {
        let release = json!({
            "title": " Discovery ", "year": 2001, "master_id": 4217,
            "artists": [{"name": "Daft Punk (2)", "join": "&"}, {"name": "Romanthony*", "join": ""}],
            "genres": ["Electronic", " Electronic", ""], "styles": "ab",
            "images": [{"type": "secondary", "uri": "https://i.discogs.com/2.jpg"},
                       {"type": "primary", "uri": "https://i.discogs.com/1.jpg"}],
            "labels": [{"name": "Virgin", "catno": "V1"}], "country": "France"
        });
        let values = parse_release(&release).unwrap();
        assert_eq!(
            values.artist_name.as_deref(),
            Some("Daft Punk & Romanthony")
        );
        assert_eq!(
            values.title.as_deref(),
            Some("Daft Punk & Romanthony - Discovery")
        );
        assert_eq!(
            values.image_url.as_deref(),
            Some("https://i.discogs.com/1.jpg")
        );
        assert_eq!(values.external_master_id.as_deref(), Some("4217"));
        assert_eq!(
            (values.release_year, values.original_year),
            (Some(2001), None)
        );
        assert_eq!(values.status, "pending_master");
        assert_eq!(values.genres, ["Electronic"]);
        assert_eq!(values.styles, ["a", "b"]);
        assert_eq!(values.edition.label.as_deref(), Some("Virgin"));
    }

    #[test]
    fn a_sparse_release_keeps_what_the_album_has() {
        let values = parse_release(&json!({"year": 1972.0, "master_id": 0})).unwrap();
        assert_eq!(values.title, None);
        assert_eq!(values.image_url, None);
        assert_eq!(values.release_year, None);
        assert_eq!(values.status, "ok");
        assert!(parse_release(&json!({"title": 5})).is_err());
        assert!(parse_release(&json!([1])).is_err());
    }
}
