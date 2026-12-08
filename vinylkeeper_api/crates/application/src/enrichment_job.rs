//! The nightly backfill of Discogs metadata (app/cli/enrich_albums.py and the batch methods of
//! AlbumEnrichmentService). Resumable and idempotent: only albums still pending are fetched, and
//! each write is committed at once, so a run can be stopped and started again.

use std::future::Future;
use std::time::Duration;

use time::OffsetDateTime;
use vinylkeeper_domain::discogs_usage::DiscogsSource;

use crate::discogs::{ClientPace, DiscogsApi, DiscogsClients, DiscogsError};
use crate::discogs_release::{Edition, release_edition};
use crate::enrichment::{
    EnrichmentRepository, Failure, MoodOutcome, assign_rule_moods, parse_release, year_or_none,
};
use crate::error::AppError;
use crate::loose::{Shape, get, truthy};

/// The authenticated limit of Discogs is 60 requests a minute
pub const DISCOGS_MIN_INTERVAL: Duration = Duration::from_millis(1050);

/// Five attempts on 429: the night has time to wait
const BACKFILL_PACE: ClientPace = ClientPace {
    source: DiscogsSource::Enrichment,
    max_attempts: 5,
    min_interval: DISCOGS_MIN_INTERVAL,
    timeout: Duration::from_secs(20),
};

/// Progress is logged every that many albums
const PROGRESS_EVERY: usize = 25;

/// An album to fetch: its id and its Discogs release id
pub type PendingAlbum = (i32, String);

/// What a fetch of pressing details writes
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EditionUpdate {
    /// The details Discogs gave
    Fetched(Edition),
    /// Gone from Discogs: an empty format list closes the album, it is not fetched again
    Closed,
    /// Gone from Discogs: the album keeps what it has, only marked as done
    Touched,
}

/// Title, cover and artists from Discogs; None keeps the current value
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Identity {
    pub title: Option<String>,
    pub image_url: Option<String>,
    pub artist_name: Option<String>,
}

pub trait EnrichmentBacklog: EnrichmentRepository {
    /// Discogs albums never enriched, oldest first. A limit of None fetches them all.
    fn pending_releases(
        &self,
        limit: Option<i64>,
    ) -> impl Future<Output = Result<Vec<PendingAlbum>, AppError>> + Send;

    /// Masters whose original year is still to fetch, in order
    fn pending_masters(
        &self,
        limit: Option<i64>,
    ) -> impl Future<Output = Result<Vec<String>, AppError>> + Send;

    /// Albums enriched before pressing details were stored: formats is NULL until fetched
    fn pending_editions(
        &self,
        limit: Option<i64>,
    ) -> impl Future<Output = Result<Vec<PendingAlbum>, AppError>> + Send;

    /// Albums whose pressing details were stored before that moment. save_edition moves
    /// updated_at on: an interrupted run starts again where it stopped.
    fn stale_editions(
        &self,
        before: OffsetDateTime,
        limit: Option<i64>,
    ) -> impl Future<Output = Result<Vec<PendingAlbum>, AppError>> + Send;

    /// Albums enriched before the title followed Discogs: not 'artist_name - title' yet
    fn stale_titles(
        &self,
        limit: Option<i64>,
    ) -> impl Future<Output = Result<Vec<PendingAlbum>, AppError>> + Send;

    /// Pressing details only: years, tags and moods are left as they are
    fn save_edition(
        &self,
        album_id: i32,
        update: &EditionUpdate,
    ) -> impl Future<Output = Result<(), AppError>> + Send;

    /// Title, cover and artists only
    fn save_identity(
        &self,
        album_id: i32,
        identity: &Identity,
    ) -> impl Future<Output = Result<(), AppError>> + Send;
}

/// The options of the command line
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct BackfillOptions {
    /// At most that many releases, masters and pressings each
    pub limit: Option<i64>,
    pub skip_masters: bool,
    pub skip_editions: bool,
    pub refresh_titles: bool,
    pub refresh_editions_before: Option<OffsetDateTime>,
}

/// What is pending, counted without calling Discogs
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Backlog {
    pub releases: usize,
    pub masters: usize,
    pub editions: usize,
    pub titles: usize,
}

impl Backlog {
    pub fn calls(&self) -> usize {
        self.releases + self.masters + self.editions + self.titles
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct BackfillReport {
    pub enriched: usize,
    pub not_found: usize,
    pub masters_done: usize,
    pub master_rows_updated: u64,
    pub editions_done: usize,
    pub titles_refreshed: usize,
    pub with_moods: usize,
    pub without_moods: usize,
    /// Left for the next run: release ids, then master:, edition: and title: entries
    pub failed: Vec<String>,
}

/// Why one album was skipped: it stays pending for the next run
enum Skip {
    Discogs(DiscogsError),
    /// A payload the parser cannot read
    Payload(Shape),
}

impl std::fmt::Display for Skip {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Discogs(error) => error.fmt(f),
            Self::Payload(shape) => write!(f, "unreadable payload: {shape}"),
        }
    }
}

/// A database error stops the run; Discogs and payload failures skip one album
enum StepError {
    Skip(Skip),
    Fatal(AppError),
}

impl From<AppError> for StepError {
    fn from(error: AppError) -> Self {
        Self::Fatal(error)
    }
}

impl From<DiscogsError> for StepError {
    fn from(error: DiscogsError) -> Self {
        Self::Skip(Skip::Discogs(error))
    }
}

impl From<Shape> for StepError {
    fn from(shape: Shape) -> Self {
        Self::Skip(Skip::Payload(shape))
    }
}

pub struct BackfillService<R, C> {
    repository: R,
    clients: C,
}

impl<R: EnrichmentBacklog, C: DiscogsClients> BackfillService<R, C> {
    pub fn new(repository: R, clients: C) -> Self {
        Self {
            repository,
            clients,
        }
    }

    /// The dry run: what a run would fetch. Masters of pending releases are not known yet.
    pub async fn backlog(&self, options: &BackfillOptions) -> Result<Backlog, AppError> {
        let limit = options.limit;
        let mut editions = self.repository.pending_editions(limit).await?.len();
        if let Some(before) = options.refresh_editions_before {
            editions += self.repository.stale_editions(before, limit).await?.len();
        }
        Ok(Backlog {
            releases: self.repository.pending_releases(limit).await?.len(),
            masters: self.repository.pending_masters(limit).await?.len(),
            editions,
            titles: if options.refresh_titles {
                self.repository.stale_titles(limit).await?.len()
            } else {
                0
            },
        })
    }

    pub async fn run(&self, options: &BackfillOptions) -> Result<BackfillReport, AppError> {
        let client = self.clients.client(BACKFILL_PACE);
        let mut report = BackfillReport::default();
        let enriched = self.releases(&client, options.limit, &mut report).await?;
        // Styles are known now: moods do not wait for the longer masters pass
        if !enriched.is_empty() {
            self.moods(&enriched, &mut report).await?;
        }
        if !options.skip_masters {
            self.masters(&client, options.limit, &mut report).await?;
        }
        if !options.skip_editions {
            let pending = self.repository.pending_editions(options.limit).await?;
            self.editions(&client, pending, EditionUpdate::Closed, &mut report)
                .await?;
        }
        if options.refresh_titles {
            self.titles(&client, options.limit, &mut report).await?;
        }
        if let Some(before) = options.refresh_editions_before {
            let pending = self
                .repository
                .stale_editions(before, options.limit)
                .await?;
            self.editions(&client, pending, EditionUpdate::Touched, &mut report)
                .await?;
        }
        Ok(report)
    }

    /// The albums enriched by this pass
    async fn releases(
        &self,
        client: &C::Client,
        limit: Option<i64>,
        report: &mut BackfillReport,
    ) -> Result<Vec<i32>, AppError> {
        let pending = self.repository.pending_releases(limit).await?;
        tracing::info!("Album enrichment: {} release(s) to fetch", pending.len());
        let mut enriched = Vec::new();
        for (index, (album_id, external_album_id)) in pending.iter().enumerate() {
            match self.release(client, *album_id, external_album_id).await {
                Ok(true) => {
                    report.enriched += 1;
                    enriched.push(*album_id);
                }
                Ok(false) => report.not_found += 1,
                Err(StepError::Skip(skip)) => {
                    tracing::warn!("Album enrichment: release {external_album_id} skipped: {skip}");
                    report.failed.push(external_album_id.clone());
                }
                Err(StepError::Fatal(error)) => return Err(error),
            }
            progress(index, pending.len(), "releases");
        }
        Ok(enriched)
    }

    /// True when enriched, false when gone from Discogs
    async fn release(
        &self,
        client: &C::Client,
        album_id: i32,
        external_album_id: &str,
    ) -> Result<bool, StepError> {
        let Some(data) = client
            .get(&format!("/releases/{external_album_id}"))
            .await?
        else {
            self.repository.mark_not_found(album_id).await?;
            return Ok(false);
        };
        let release = parse_release(&data)?;
        self.repository.save_release(album_id, &release).await?;
        Ok(true)
    }

    async fn moods(&self, album_ids: &[i32], report: &mut BackfillReport) -> Result<(), AppError> {
        let rules = self.repository.mood_rules().await?;
        let mood_ids = self.repository.mood_ids().await?;
        for album_id in album_ids {
            match assign_rule_moods(&self.repository, *album_id, &rules, &mood_ids).await {
                Ok(MoodOutcome::WithMoods) => report.with_moods += 1,
                Ok(MoodOutcome::WithoutMoods) => report.without_moods += 1,
                Ok(MoodOutcome::Skipped) => {}
                Err(error) => return Err(fatal(error)),
            }
        }
        Ok(())
    }

    async fn masters(
        &self,
        client: &C::Client,
        limit: Option<i64>,
        report: &mut BackfillReport,
    ) -> Result<(), AppError> {
        let masters = self.repository.pending_masters(limit).await?;
        tracing::info!("Album enrichment: {} master(s) to fetch", masters.len());
        for (index, master) in masters.iter().enumerate() {
            match self.master(client, master).await {
                Ok(rows) => {
                    report.master_rows_updated += rows;
                    report.masters_done += 1;
                }
                Err(StepError::Skip(skip)) => {
                    tracing::warn!("Album enrichment: master {master} skipped: {skip}");
                    report.failed.push(format!("master:{master}"));
                }
                Err(StepError::Fatal(error)) => return Err(error),
            }
            progress(index, masters.len(), "masters");
        }
        Ok(())
    }

    /// The original year of a master, reusing one known for another pressing
    async fn master(&self, client: &C::Client, master: &str) -> Result<u64, StepError> {
        let year = match self.repository.known_original_year(master).await? {
            Some(year) => Some(year),
            None => match client.get(&format!("/masters/{master}")).await? {
                Some(data) if truthy(&data) => year_or_none(get(&data, "year")?),
                _ => None,
            },
        };
        Ok(self.repository.save_master_year(master, year).await?)
    }

    async fn editions(
        &self,
        client: &C::Client,
        pending: Vec<PendingAlbum>,
        when_gone: EditionUpdate,
        report: &mut BackfillReport,
    ) -> Result<(), AppError> {
        tracing::info!("Album enrichment: {} pressing(s) to fetch", pending.len());
        for (index, (album_id, external_album_id)) in pending.iter().enumerate() {
            match self
                .edition(client, *album_id, external_album_id, &when_gone)
                .await
            {
                Ok(()) => report.editions_done += 1,
                Err(StepError::Skip(skip)) => {
                    tracing::warn!(
                        "Album enrichment: pressing of {external_album_id} skipped: {skip}"
                    );
                    report.failed.push(format!("edition:{external_album_id}"));
                }
                Err(StepError::Fatal(error)) => return Err(error),
            }
            progress(index, pending.len(), "pressings");
        }
        Ok(())
    }

    async fn edition(
        &self,
        client: &C::Client,
        album_id: i32,
        external_album_id: &str,
        when_gone: &EditionUpdate,
    ) -> Result<(), StepError> {
        let data = client
            .get(&format!("/releases/{external_album_id}"))
            .await?;
        let update = match data.filter(truthy) {
            Some(data) => EditionUpdate::Fetched(release_edition(&data)?),
            None => when_gone.clone(),
        };
        Ok(self.repository.save_edition(album_id, &update).await?)
    }

    async fn titles(
        &self,
        client: &C::Client,
        limit: Option<i64>,
        report: &mut BackfillReport,
    ) -> Result<(), AppError> {
        let pending = self.repository.stale_titles(limit).await?;
        tracing::info!("Album enrichment: {} title(s) to refresh", pending.len());
        for (index, (album_id, external_album_id)) in pending.iter().enumerate() {
            match self.title(client, *album_id, external_album_id).await {
                Ok(true) => report.titles_refreshed += 1,
                Ok(false) => {}
                Err(StepError::Skip(skip)) => {
                    tracing::warn!(
                        "Album enrichment: title of {external_album_id} skipped: {skip}"
                    );
                    report.failed.push(format!("title:{external_album_id}"));
                }
                Err(StepError::Fatal(error)) => return Err(error),
            }
            progress(index, pending.len(), "titles");
        }
        Ok(())
    }

    /// False when gone from Discogs: the album keeps what it has
    async fn title(
        &self,
        client: &C::Client,
        album_id: i32,
        external_album_id: &str,
    ) -> Result<bool, StepError> {
        let Some(data) = client
            .get(&format!("/releases/{external_album_id}"))
            .await?
            .filter(truthy)
        else {
            return Ok(false);
        };
        let release = parse_release(&data)?;
        let identity = Identity {
            title: release.title,
            image_url: release.image_url,
            artist_name: release.artist_name,
        };
        self.repository.save_identity(album_id, &identity).await?;
        Ok(true)
    }
}

fn progress(index: usize, total: usize, what: &str) {
    let done = index + 1;
    if done.is_multiple_of(PROGRESS_EVERY) {
        tracing::info!("Album enrichment: {done}/{total} {what} processed");
    }
}

/// A failure of the mood step: the database, or a mood missing from the moods table
fn fatal(error: Failure) -> AppError {
    match error.downcast::<AppError>() {
        Ok(error) => *error,
        Err(other) => AppError::Unexpected(other),
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;
    use std::sync::{Arc, Mutex};

    use serde_json::{Value, json};

    use super::*;
    use crate::discogs::{Authorization, DiscogsAnswer};
    use crate::enrichment::{AlbumTags, ReleaseValues};
    use vinylkeeper_domain::moods::MoodRules;

    /// Discogs answers by path: a payload, a 404 (None) or a failure
    #[derive(Clone, Default)]
    struct Discogs(Arc<HashMap<String, Result<Option<Value>, DiscogsError>>>);

    impl DiscogsApi for Discogs {
        async fn get(&self, path: &str) -> Result<Option<Value>, DiscogsError> {
            self.0.get(path).cloned().unwrap_or(Ok(None))
        }

        async fn fetch(&self, _: &str) -> Result<DiscogsAnswer, DiscogsError> {
            unreachable!("the job never fetches raw answers")
        }
    }

    impl DiscogsClients for Discogs {
        type Client = Self;

        fn client(&self, _: ClientPace) -> Self {
            self.clone()
        }

        fn signed_client(&self, _: ClientPace, _: Authorization) -> Self {
            self.clone()
        }
    }

    /// The albums of the job and what was written
    #[derive(Default)]
    struct Albums {
        releases: Vec<PendingAlbum>,
        masters: Vec<String>,
        editions: Vec<PendingAlbum>,
        stale_editions: Vec<PendingAlbum>,
        titles: Vec<PendingAlbum>,
        known_years: HashMap<String, i32>,
        curated: Vec<i32>,
        written: Mutex<Vec<String>>,
        styles: Mutex<HashMap<i32, Vec<String>>>,
    }

    impl Albums {
        fn wrote(&self, line: String) {
            self.written.lock().unwrap().push(line);
        }

        fn written(&self) -> Vec<String> {
            self.written.lock().unwrap().clone()
        }
    }

    fn limited<T: Clone>(items: &[T], limit: Option<i64>) -> Vec<T> {
        let count = limit.map_or(items.len(), |limit| limit as usize);
        items.iter().take(count).cloned().collect()
    }

    impl EnrichmentRepository for &Albums {
        async fn pending_release(&self, _: &str) -> Result<Option<i32>, AppError> {
            Ok(None)
        }

        async fn save_release(
            &self,
            album_id: i32,
            release: &ReleaseValues,
        ) -> Result<(), AppError> {
            self.styles
                .lock()
                .unwrap()
                .insert(album_id, release.styles.clone());
            self.wrote(format!("release {album_id} {}", release.status));
            Ok(())
        }

        async fn mark_not_found(&self, album_id: i32) -> Result<(), AppError> {
            self.wrote(format!("not found {album_id}"));
            Ok(())
        }

        async fn pending_master(&self, _: i32) -> Result<Option<String>, AppError> {
            Ok(None)
        }

        async fn known_original_year(&self, master: &str) -> Result<Option<i32>, AppError> {
            Ok(self.known_years.get(master).copied())
        }

        async fn save_master_year(&self, master: &str, year: Option<i32>) -> Result<u64, AppError> {
            self.wrote(format!("master {master} {year:?}"));
            Ok(2)
        }

        async fn mood_rules(&self) -> Result<MoodRules, AppError> {
            let mut rules = MoodRules::new();
            rules.insert("Hard Bop".into(), vec![("energetic".into(), 2)]);
            Ok(rules)
        }

        async fn mood_ids(&self) -> Result<HashMap<String, i32>, AppError> {
            Ok(HashMap::from([("energetic".to_owned(), 7)]))
        }

        async fn enriched_tags(&self, album_id: i32) -> Result<Option<AlbumTags>, AppError> {
            Ok(self
                .styles
                .lock()
                .unwrap()
                .get(&album_id)
                .map(|styles| AlbumTags {
                    styles: styles.clone(),
                    genres: Vec::new(),
                }))
        }

        async fn has_curated_moods(&self, album_id: i32) -> Result<bool, AppError> {
            Ok(self.curated.contains(&album_id))
        }

        async fn replace_rule_moods(&self, album_id: i32, ids: &[i32]) -> Result<(), AppError> {
            self.wrote(format!("moods {album_id} {ids:?}"));
            Ok(())
        }
    }

    impl EnrichmentBacklog for &Albums {
        async fn pending_releases(
            &self,
            limit: Option<i64>,
        ) -> Result<Vec<PendingAlbum>, AppError> {
            Ok(limited(&self.releases, limit))
        }

        async fn pending_masters(&self, limit: Option<i64>) -> Result<Vec<String>, AppError> {
            Ok(limited(&self.masters, limit))
        }

        async fn pending_editions(
            &self,
            limit: Option<i64>,
        ) -> Result<Vec<PendingAlbum>, AppError> {
            Ok(limited(&self.editions, limit))
        }

        async fn stale_editions(
            &self,
            _: OffsetDateTime,
            limit: Option<i64>,
        ) -> Result<Vec<PendingAlbum>, AppError> {
            Ok(limited(&self.stale_editions, limit))
        }

        async fn stale_titles(&self, limit: Option<i64>) -> Result<Vec<PendingAlbum>, AppError> {
            Ok(limited(&self.titles, limit))
        }

        async fn save_edition(
            &self,
            album_id: i32,
            update: &EditionUpdate,
        ) -> Result<(), AppError> {
            let what = match update {
                EditionUpdate::Fetched(edition) => format!("{:?}", edition.formats),
                EditionUpdate::Closed => "closed".to_owned(),
                EditionUpdate::Touched => "touched".to_owned(),
            };
            self.wrote(format!("edition {album_id} {what}"));
            Ok(())
        }

        async fn save_identity(&self, album_id: i32, identity: &Identity) -> Result<(), AppError> {
            self.wrote(format!("identity {album_id} {:?}", identity.title));
            Ok(())
        }
    }

    fn discogs(answers: Vec<(&str, Result<Option<Value>, DiscogsError>)>) -> Discogs {
        Discogs(Arc::new(
            answers
                .into_iter()
                .map(|(path, answer)| (path.to_owned(), answer))
                .collect(),
        ))
    }

    fn album(id: i32, release: &str) -> PendingAlbum {
        (id, release.to_owned())
    }

    #[tokio::test]
    async fn a_run_enriches_then_gives_moods_then_resolves_masters() {
        let albums = Albums {
            releases: vec![
                album(1, "11"),
                album(2, "12"),
                album(3, "13"),
                album(4, "14"),
            ],
            masters: vec!["500".into(), "600".into()],
            known_years: HashMap::from([("600".to_owned(), 1958)]),
            curated: vec![4],
            ..Albums::default()
        };
        let release = json!({"title": "Moanin'", "styles": ["Hard Bop"], "master_id": 500});
        let service = BackfillService::new(
            &albums,
            discogs(vec![
                ("/releases/11", Ok(Some(release.clone()))),
                // 12 is gone from Discogs: no answer is a 404
                ("/releases/13", Err(DiscogsError::Unavailable("429".into()))),
                ("/releases/14", Ok(Some(release))),
                ("/masters/500", Ok(Some(json!({"year": 1959})))),
            ]),
        );
        let report = service.run(&BackfillOptions::default()).await.unwrap();

        assert_eq!((report.enriched, report.not_found), (2, 1));
        assert_eq!(report.failed, ["13"]);
        // The curated album keeps its moods
        assert_eq!((report.with_moods, report.without_moods), (1, 0));
        assert_eq!((report.masters_done, report.master_rows_updated), (2, 4));
        assert_eq!(
            albums.written(),
            [
                "release 1 pending_master",
                "not found 2",
                "release 4 pending_master",
                "moods 1 [7]",
                "master 500 Some(1959)",
                // Known from another pressing: no call
                "master 600 Some(1958)",
            ]
        );
    }

    #[tokio::test]
    async fn options_choose_the_steps() {
        let albums = Albums {
            masters: vec!["500".into()],
            editions: vec![album(1, "11"), album(2, "12")],
            stale_editions: vec![album(3, "13")],
            titles: vec![album(4, "14"), album(5, "15")],
            ..Albums::default()
        };
        let pressing = json!({"title": "Honey", "artists": [{"name": "Hirt*"}],
                              "formats": [{"name": "Vinyl", "qty": "2"}]});
        let service = BackfillService::new(
            &albums,
            discogs(vec![
                ("/releases/11", Ok(Some(pressing.clone()))),
                ("/releases/14", Ok(Some(pressing))),
                (
                    "/releases/15",
                    Err(DiscogsError::AccessDenied("403".into())),
                ),
            ]),
        );
        let report = service
            .run(&BackfillOptions {
                skip_masters: true,
                refresh_titles: true,
                refresh_editions_before: Some(OffsetDateTime::UNIX_EPOCH),
                ..BackfillOptions::default()
            })
            .await
            .unwrap();

        assert_eq!(report.masters_done, 0);
        assert_eq!((report.editions_done, report.titles_refreshed), (3, 1));
        assert_eq!(report.failed, ["title:15"]);
        assert_eq!(
            albums.written(),
            [
                "edition 1 [\"2 × Vinyl\"]",
                // Gone from Discogs: closed when never fetched, only touched when refreshed
                "edition 2 closed",
                "identity 4 Some(\"Hirt - Honey\")",
                "edition 3 touched",
            ]
        );

        let limited = service
            .backlog(&BackfillOptions {
                limit: Some(1),
                refresh_titles: true,
                refresh_editions_before: Some(OffsetDateTime::UNIX_EPOCH),
                ..BackfillOptions::default()
            })
            .await
            .unwrap();
        assert_eq!(
            limited,
            Backlog {
                releases: 0,
                masters: 1,
                editions: 2,
                titles: 1
            }
        );
        assert_eq!(limited.calls(), 4);
    }

    #[tokio::test]
    async fn an_unreadable_payload_skips_the_album_only() {
        let albums = Albums {
            releases: vec![album(1, "11"), album(2, "12")],
            ..Albums::default()
        };
        let service = BackfillService::new(
            &albums,
            discogs(vec![
                ("/releases/11", Ok(Some(json!({"title": 5})))),
                ("/releases/12", Ok(Some(json!({"title": "Kept"})))),
            ]),
        );
        let report = service
            .run(&BackfillOptions {
                skip_masters: true,
                skip_editions: true,
                ..BackfillOptions::default()
            })
            .await
            .unwrap();
        assert_eq!(report.failed, ["11"]);
        assert_eq!(report.enriched, 1);
        assert_eq!((report.with_moods, report.without_moods), (0, 1));
    }
}
