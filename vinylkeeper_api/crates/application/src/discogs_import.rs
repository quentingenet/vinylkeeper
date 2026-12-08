//! Import of the collection, and of the wantlist when asked, of the Discogs account a member
//! connected (DiscogsImportService of app/services/discogs_import_service.py).
//!
//! A page of a Discogs collection holds 100 releases with their artists, year, genres, styles,
//! master, label, catalogue number, formats and cover: everything the enrichment would fetch
//! release by release, except the country. The albums are written already enriched, with their
//! moods. Imports run one at a time on the whole server (an advisory lock), at one request every
//! two seconds: the rate limit of Discogs is shared with the live search.
//!
//! Every commit of Python is a transaction here: a batch of records with its counters, or the
//! counters alone while pages are read. A failure leaves what the committed batches wrote.

use std::collections::{HashMap, HashSet};
use std::future::Future;
use std::sync::Arc;
use std::time::Duration;

use serde_json::Value;
use time::OffsetDateTime;
use vinylkeeper_domain::discogs::is_discogs_image;
use vinylkeeper_domain::discogs_import::{
    IMPORT_MIN_INTERVAL_MS, ImportFailure, ImportList, MAX_ITEMS, NEW_COLLECTION_DESCRIPTION,
    PAGE_SIZE, STALE_AFTER_SECONDS, UNEXPECTED_FAILURE, UNEXPECTED_WANTLIST_FAILURE,
    WRITE_BATCH_SIZE, new_collection_name,
};
use vinylkeeper_domain::discogs_usage::DiscogsSource;
use vinylkeeper_domain::moods::MoodRules;
use vinylkeeper_domain::text::python_repr;

use crate::collection_edits::{free_name, model_name, save_base_name};
use crate::discogs::{Authorization, ClientPace, DiscogsApi, DiscogsClients, DiscogsError};
use crate::discogs_oauth::{
    DiscogsConnectionRepository, DiscogsOAuthService, OAuthGateway, TokenCipher,
};
use crate::enrichment::{
    AlbumTags, IMAGE_URL_MAX_LENGTH, ReleaseValues, parse_release, rule_mood_ids,
};
use crate::error::AppError;
use crate::loose::{Shape, get, items, or_none, py_eq, py_int};

/// Five attempts on 429, half of the requests a minute of the member's token
const RUN_PACE: ClientPace = ClientPace {
    source: DiscogsSource::Import,
    max_attempts: 5,
    min_interval: Duration::from_millis(IMPORT_MIN_INTERVAL_MS),
    timeout: Duration::from_secs(30),
};

/// A single attempt: a request worker never waits on the backoff of Discogs
const PREVIEW_PACE: ClientPace = ClientPace {
    source: DiscogsSource::Import,
    max_attempts: 1,
    min_interval: Duration::from_millis(1050),
    timeout: Duration::from_secs(30),
};

pub const QUEUED: &str = "queued";
pub const RUNNING: &str = "running";
pub const DONE: &str = "done";
pub const FAILED: &str = "failed";

/// A row of discogs_imports: progress while the import runs, summary once done
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImportJob {
    pub id: i32,
    pub user_id: i32,
    /// None once the collection is deleted
    pub collection_id: Option<i32>,
    pub discogs_username: String,
    pub saved_copy_collection_id: Option<i32>,
    pub saved_copy_name: Option<String>,
    pub created_collection: bool,
    pub status: String,
    pub pages_total: i32,
    pub pages_done: i32,
    pub items_total: i32,
    pub vinyl_found: i32,
    pub other_formats: i32,
    pub added: i32,
    pub copies_added: i32,
    pub already_in_collection: i32,
    pub other_pressings: i32,
    pub in_other_collections: i32,
    pub include_wantlist: bool,
    /// "collection", then "wantlist": what pages_total and pages_done count
    pub phase: String,
    pub wantlist_items_total: i32,
    pub wantlist_vinyl_found: i32,
    pub wantlist_other_formats: i32,
    pub wantlist_added: i32,
    pub wantlist_already_in_wishlist: i32,
    pub wantlist_owned: i32,
    pub wantlist_other_pressings_owned: i32,
    pub wantlist_error: Option<String>,
    pub error_message: Option<String>,
    pub created_at: OffsetDateTime,
    pub updated_at: OffsetDateTime,
    pub finished_at: Option<OffsetDateTime>,
}

/// A queued import, as create_import writes it
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewImport {
    pub user_id: i32,
    pub collection_id: i32,
    pub discogs_username: String,
    pub created_collection: bool,
    /// Id and name of the save of the collection, made or found before importing
    pub saved_copy: Option<(i32, String)>,
    pub include_wantlist: bool,
}

/// A collection of the member, receiving the records
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OwnedCollection {
    pub name: String,
    /// Some when the collection is itself a save
    pub saved_from: Option<i32>,
}

/// A wanted release written to the wishlist
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewWish<'a> {
    pub user_id: i32,
    pub external_id: &'a str,
    pub entity_type_id: i32,
    pub external_source_id: i32,
    pub title: Option<&'a str>,
    pub image_url: Option<&'a str>,
}

/// The writes of one commit of Python, in one transaction. Dropped without commit, it is rolled
/// back.
pub trait ImportUnit: Send {
    fn owned_collection(
        &mut self,
        collection_id: i32,
        user_id: i32,
    ) -> impl Future<Output = Result<Option<OwnedCollection>, AppError>> + Send;

    /// Names of the owner's collections starting with the prefix, to find a free one
    fn names_starting_with(
        &mut self,
        owner_id: i32,
        prefix: &str,
    ) -> impl Future<Output = Result<Vec<String>, AppError>> + Send;

    /// A new private collection
    fn create_collection(
        &mut self,
        owner_id: i32,
        name: &str,
        description: &str,
    ) -> impl Future<Output = Result<i32, AppError>> + Send;

    /// The save of the collection, id and name, if any
    fn save_of(
        &mut self,
        collection_id: i32,
    ) -> impl Future<Output = Result<Option<(i32, String)>, AppError>> + Send;

    /// The day in Paris, as the name of a save gives it
    fn paris_today(&mut self) -> impl Future<Output = Result<String, AppError>> + Send;

    /// A private copy of the collection with its records, copies and artists
    fn save_copy(
        &mut self,
        source_id: i32,
        name: &str,
    ) -> impl Future<Output = Result<i32, AppError>> + Send;

    fn insert_import(
        &mut self,
        import: &NewImport,
    ) -> impl Future<Output = Result<ImportJob, AppError>> + Send;

    /// The ids of the source discogs and of the entity type album
    fn source_id(&mut self) -> impl Future<Output = Result<i32, AppError>> + Send;
    fn album_entity_type_id(&mut self) -> impl Future<Output = Result<i32, AppError>> + Send;

    /// external id -> (album id, still waiting for its Discogs metadata)
    fn albums_by_external_id(
        &mut self,
        source_id: i32,
        external_ids: &[String],
    ) -> impl Future<Output = Result<HashMap<String, (i32, bool)>, AppError>> + Send;

    /// A new album, enriched. One added meanwhile by a member is left as it is.
    fn insert_album(
        &mut self,
        source_id: i32,
        external_id: &str,
        values: &ReleaseValues,
    ) -> impl Future<Output = Result<(), AppError>> + Send;

    /// The metadata of an album still waiting for the enrichment; a missing title or cover
    /// keeps the one it has
    fn fill_pending_album(
        &mut self,
        album_id: i32,
        values: &ReleaseValues,
    ) -> impl Future<Output = Result<(), AppError>> + Send;

    fn mood_rules(&mut self) -> impl Future<Output = Result<MoodRules, AppError>> + Send;
    fn mood_ids(&mut self) -> impl Future<Output = Result<HashMap<String, i32>, AppError>> + Send;

    /// Styles and genres of those of the albums whose tags are known, by id
    fn enriched_tags(
        &mut self,
        album_ids: &[i32],
    ) -> impl Future<Output = Result<Vec<(i32, AlbumTags)>, AppError>> + Send;

    /// Those of the albums whose moods come from the LLM or a member
    fn curated(
        &mut self,
        album_ids: &[i32],
    ) -> impl Future<Output = Result<HashSet<i32>, AppError>> + Send;

    /// The rule moods of these albums replaced
    fn replace_rule_moods(
        &mut self,
        moods: &[(i32, Vec<i32>)],
    ) -> impl Future<Output = Result<(), AppError>> + Send;

    fn album_ids_in_collection(
        &mut self,
        collection_id: i32,
        album_ids: &[i32],
    ) -> impl Future<Output = Result<HashSet<i32>, AppError>> + Send;

    fn album_ids_in_other_collections(
        &mut self,
        user_id: i32,
        collection_id: i32,
        album_ids: &[i32],
    ) -> impl Future<Output = Result<HashSet<i32>, AppError>> + Send;

    /// The album with one copy per Discogs instance, its pressing to be confirmed. False when it
    /// could not get in: added by the owner meanwhile, or the collection deleted.
    fn add_album_with_copies(
        &mut self,
        collection_id: i32,
        album_id: i32,
        copies: i32,
    ) -> impl Future<Output = Result<bool, AppError>> + Send;

    /// Those of the albums in any collection of the member
    fn owned_album_ids(
        &mut self,
        user_id: i32,
        album_ids: &[i32],
    ) -> impl Future<Output = Result<HashSet<i32>, AppError>> + Send;

    fn wishlist_external_ids(
        &mut self,
        user_id: i32,
        source_id: i32,
        entity_type_id: i32,
        external_ids: &[String],
    ) -> impl Future<Output = Result<HashSet<String>, AppError>> + Send;

    /// False when the wish got there meanwhile
    fn add_to_wishlist(
        &mut self,
        wish: &NewWish<'_>,
    ) -> impl Future<Output = Result<bool, AppError>> + Send;

    /// Removes the collection created for a failed import, unless records got into it. True
    /// when removed.
    fn delete_empty_collection(
        &mut self,
        collection_id: i32,
    ) -> impl Future<Output = Result<bool, AppError>> + Send;

    /// The status, phase, counters, messages and end of the job; updated_at set to now
    fn save_job(&mut self, job: &ImportJob) -> impl Future<Output = Result<(), AppError>> + Send;

    fn commit(self) -> impl Future<Output = Result<(), AppError>> + Send;
}

/// discogs_imports and the reads outside a batch. Each method commits its own work.
pub trait DiscogsImportRepository: Send + Sync {
    type Unit: ImportUnit;
    type Lock: Send;

    fn begin(&self) -> impl Future<Output = Result<Self::Unit, AppError>> + Send;

    /// A queued or running import of the member
    fn has_active_import(
        &self,
        user_id: i32,
    ) -> impl Future<Output = Result<bool, AppError>> + Send;

    fn latest_import(
        &self,
        user_id: i32,
    ) -> impl Future<Output = Result<Option<ImportJob>, AppError>> + Send;

    fn job(&self, id: i32) -> impl Future<Output = Result<Option<ImportJob>, AppError>> + Send;

    /// Username and collection name of an import, for the logs
    fn import_labels(
        &self,
        user_id: i32,
        collection_id: Option<i32>,
    ) -> impl Future<Output = Result<(Option<String>, Option<String>), AppError>> + Send;

    /// Imports left running by a stopped worker queued again: only while holding the lock
    fn requeue_running(&self) -> impl Future<Output = Result<u64, AppError>> + Send;

    fn next_queued(&self) -> impl Future<Output = Result<Option<ImportJob>, AppError>> + Send;

    fn has_queued(&self) -> impl Future<Output = Result<bool, AppError>> + Send;

    fn save_job(&self, job: &ImportJob) -> impl Future<Output = Result<(), AppError>> + Send;

    /// Works (Discogs masters) of the collection
    fn masters_in_collection(
        &self,
        collection_id: i32,
    ) -> impl Future<Output = Result<HashSet<String>, AppError>> + Send;

    /// Works in the collections of the member
    fn owned_masters(
        &self,
        user_id: i32,
    ) -> impl Future<Output = Result<HashSet<String>, AppError>> + Send;

    /// The import lock of the whole server, None when another run holds it
    fn try_lock(&self) -> impl Future<Output = Result<Option<Self::Lock>, AppError>> + Send;

    fn release(&self, lock: Self::Lock) -> impl Future<Output = ()> + Send;
}

/// The Discogs connections imports read as
pub trait ImportConnections: Send + Sync {
    /// (Discogs username, Authorization) of the member's connection, if it can sign
    fn authorization_for(
        &self,
        member_id: i32,
    ) -> impl Future<Output = Result<Option<(String, Authorization)>, AppError>> + Send;

    fn connected_username(
        &self,
        member_id: i32,
    ) -> impl Future<Output = Result<Option<String>, AppError>> + Send;
}

impl<R, G, C> ImportConnections for DiscogsOAuthService<R, G, C>
where
    R: DiscogsConnectionRepository,
    G: OAuthGateway,
    C: TokenCipher,
{
    async fn authorization_for(
        &self,
        member_id: i32,
    ) -> Result<Option<(String, Authorization)>, AppError> {
        DiscogsOAuthService::authorization_for(self, member_id).await
    }

    async fn connected_username(&self, member_id: i32) -> Result<Option<String>, AppError> {
        DiscogsOAuthService::connected_username(self, member_id).await
    }
}

/// The sizes found on Discogs before importing
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImportPreview {
    pub discogs_username: String,
    pub items_total: i64,
    /// None when the wantlist cannot be read: private, or Discogs not answering
    pub wantlist_items_total: Option<i64>,
    pub wantlist_private: bool,
}

/// A vinyl release of the list, and how many times it is in it
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CollectedRelease {
    pub external_id: String,
    pub values: ReleaseValues,
    pub copies: i32,
}

type Failure = Box<dyn std::error::Error + Send + Sync>;

/// Why an import stops: a refusal told to the member, or anything else
enum Stop {
    Import(ImportFailure),
    Unexpected(Failure),
}

impl From<ImportFailure> for Stop {
    fn from(failure: ImportFailure) -> Self {
        Self::Import(failure)
    }
}

impl From<AppError> for Stop {
    fn from(error: AppError) -> Self {
        Self::Unexpected(Box::new(error))
    }
}

impl From<Shape> for Stop {
    fn from(error: Shape) -> Self {
        Self::Unexpected(Box::new(error))
    }
}

impl From<std::num::TryFromIntError> for Stop {
    fn from(error: std::num::TryFromIntError) -> Self {
        Self::Unexpected(Box::new(error))
    }
}

pub struct DiscogsImportService<R, C, O> {
    repository: R,
    clients: C,
    connections: Arc<O>,
}

impl<R, C, O> DiscogsImportService<R, C, O>
where
    R: DiscogsImportRepository,
    C: DiscogsClients,
    O: ImportConnections,
{
    pub fn new(repository: R, clients: C, connections: Arc<O>) -> Self {
        Self {
            repository,
            clients,
            connections,
        }
    }

    /// Size of the connected collection and of its wantlist. A wantlist that cannot be read
    /// does not fail the preview: the collection can still be imported without it.
    pub async fn preview(&self, member_id: i32) -> Result<ImportPreview, AppError> {
        let Some((discogs_username, authorization)) =
            self.connections.authorization_for(member_id).await?
        else {
            return Err(AppError::DiscogsNotConnected);
        };
        let client = self.clients.signed_client(PREVIEW_PACE, authorization);
        let collection = ImportList::Collection.path(&discogs_username, 1, 1);
        let data = read(&client, &collection, ImportList::Collection)
            .await
            .map_err(preview_error)?;
        let items_total = items_count(&data).map_err(AppError::unexpected)?;
        let wants = ImportList::Wantlist.path(&discogs_username, 1, 1);
        let (wantlist_items_total, wantlist_private) =
            match read(&client, &wants, ImportList::Wantlist).await {
                Ok(data) => (
                    Some(items_count(&data).map_err(AppError::unexpected)?),
                    false,
                ),
                Err(failure) => (None, failure.reason() == "private"),
            };
        Ok(ImportPreview {
            discogs_username,
            items_total,
            wantlist_items_total,
            wantlist_private,
        })
    }

    /// Queues an import into one of the member's collections, or into a new one when
    /// collection_id is None: deleting that collection then undoes the import
    pub async fn create(
        &self,
        member_id: i32,
        collection_id: Option<i64>,
        save_copy: bool,
        include_wantlist: bool,
    ) -> Result<ImportJob, AppError> {
        let Some(discogs_username) = self.connections.connected_username(member_id).await? else {
            return Err(AppError::DiscogsNotConnected);
        };
        if self.repository.has_active_import(member_id).await? {
            return Err(AppError::InvalidState(
                "An import is already in progress: wait for it to finish".to_owned(),
            ));
        }
        let created_collection = collection_id.is_none();
        let mut unit = self.repository.begin().await?;
        let mut saved_copy = None;
        let collection_id = match collection_id {
            None => {
                let base = new_collection_name(&discogs_username);
                let name = free_collection_name(&mut unit, member_id, base).await?;
                unit.create_collection(member_id, &name, NEW_COLLECTION_DESCRIPTION)
                    .await?
            }
            Some(collection_id) => {
                // An id the integer column cannot hold fails when asyncpg encodes it: a bare 500
                let collection_id = i32::try_from(collection_id).map_err(AppError::unexpected)?;
                let Some(collection) = unit.owned_collection(collection_id, member_id).await?
                else {
                    return Err(AppError::ImportTargetNotOwned { collection_id });
                };
                if save_copy && collection.saved_from.is_none() {
                    // One save per collection: an existing one is the copy to restore from. Same
                    // commit as the import: no import without its saved copy.
                    saved_copy = Some(match unit.save_of(collection_id).await? {
                        Some(save) => save,
                        None => {
                            let today = unit.paris_today().await?;
                            let base = save_base_name(&collection.name, &today);
                            let name = free_collection_name(&mut unit, member_id, base).await?;
                            (unit.save_copy(collection_id, &name).await?, name)
                        }
                    });
                }
                collection_id
            }
        };
        let job = unit
            .insert_import(&NewImport {
                user_id: member_id,
                collection_id,
                discogs_username,
                created_collection,
                saved_copy,
                include_wantlist,
            })
            .await?;
        unit.commit().await?;
        let description = self.describe(&job).await?;
        tracing::info!("Activity: {description}: queued");
        Ok(job)
    }

    /// The latest import of the member, and whether it waits for a run that will not come
    pub async fn latest(&self, member_id: i32) -> Result<(Option<ImportJob>, bool), AppError> {
        let job = self.repository.latest_import(member_id).await?;
        let stalled = job.as_ref().is_some_and(|job| {
            (job.status == QUEUED || job.status == RUNNING)
                && job.updated_at
                    < OffsetDateTime::now_utc() - time::Duration::seconds(STALE_AFTER_SECONDS)
        });
        Ok((job, stalled))
    }

    /// Runs the queued imports one after the other. A run going on elsewhere takes the new
    /// import instead. Never fails.
    pub async fn run_queued(&self) {
        loop {
            match self.run_queued_once().await {
                Ok(true) => {}
                Ok(false) => return,
                Err(error) => {
                    tracing::error!("Discogs imports run failed: {error}");
                    return;
                }
            }
            // The lock is released: an import queued just before is not left waiting
            match self.repository.has_queued().await {
                Ok(true) => {}
                Ok(false) => return,
                Err(error) => {
                    tracing::error!("Discogs imports run failed: {error}");
                    return;
                }
            }
        }
    }

    /// The queued imports run while holding the import lock. False when another run holds it.
    async fn run_queued_once(&self) -> Result<bool, AppError> {
        let Some(lock) = self.repository.try_lock().await? else {
            return Ok(false);
        };
        let ran = self.run_while_locked().await;
        self.repository.release(lock).await;
        ran.map(|()| true)
    }

    async fn run_while_locked(&self) -> Result<(), AppError> {
        // Holding the lock: nothing else runs an import, a running one was left by a stopped
        // worker
        self.repository.requeue_running().await?;
        while let Some(job) = self.repository.next_queued().await? {
            let client = self.import_client(&job).await?;
            self.run_import(job, client.as_ref()).await?;
        }
        Ok(())
    }

    /// A client signing as the account the member connected, None when it was disconnected or
    /// replaced by another account since the import was queued
    async fn import_client(&self, job: &ImportJob) -> Result<Option<C::Client>, AppError> {
        Ok(
            match self.connections.authorization_for(job.user_id).await? {
                Some((username, authorization)) if username == job.discogs_username => {
                    Some(self.clients.signed_client(RUN_PACE, authorization))
                }
                _ => None,
            },
        )
    }

    /// One import to its end: done, or failed with a message for the member
    async fn run_import(
        &self,
        mut job: ImportJob,
        client: Option<&C::Client>,
    ) -> Result<(), AppError> {
        job.status = RUNNING.to_owned();
        self.repository.save_job(&job).await?;
        // Read now: a failed import may remove its collection, the logs keep its name
        let description = self.describe(&job).await?;
        tracing::info!("Activity: {description}: started");
        match self.import(&mut job, client).await {
            Ok(()) => job.status = DONE.to_owned(),
            Err(stop) => {
                let message = match stop {
                    Stop::Import(failure) => failure.to_string(),
                    Stop::Unexpected(error) => {
                        tracing::error!("Discogs import {} failed: {error}", job.id);
                        UNEXPECTED_FAILURE.to_owned()
                    }
                };
                // The batch in progress is dropped: the counters are those committed
                job = self.reload(job.id).await?;
                job.status = FAILED.to_owned();
                job.error_message = Some(message);
            }
        }
        let mut unit = self.repository.begin().await?;
        if job.status == FAILED
            && job.created_collection
            && let Some(collection_id) = job.collection_id
            && unit.delete_empty_collection(collection_id).await?
        {
            job.collection_id = None;
        }
        job.finished_at = Some(OffsetDateTime::now_utc());
        unit.save_job(&job).await?;
        unit.commit().await?;
        if job.status == DONE {
            log_summary(&description, &job);
        } else {
            tracing::warn!(
                "{description}: failed, {}",
                job.error_message.as_deref().unwrap_or_default()
            );
        }
        Ok(())
    }

    async fn import(&self, job: &mut ImportJob, client: Option<&C::Client>) -> Result<(), Stop> {
        let Some(collection_id) = job.collection_id else {
            return Err(ImportFailure::CollectionDeleted.into());
        };
        let Some(client) = client else {
            return Err(ImportFailure::NotConnected.into());
        };
        // Before anything is written: the works already there tell another pressing apart
        let masters_before = self.repository.masters_in_collection(collection_id).await?;
        let items = self
            .fetch_pages(client, job, ImportList::Collection)
            .await?;
        let (releases, skipped) = collect_vinyl_releases(&items)?;
        job.vinyl_found = i32::try_from(releases.len())?;
        job.other_formats = skipped;
        self.repository.save_job(job).await?;
        for batch in releases.chunks(WRITE_BATCH_SIZE) {
            self.write_batch(job, collection_id, batch, &masters_before)
                .await?;
        }
        if job.include_wantlist {
            self.import_wantlist(job, client).await?;
        }
        Ok(())
    }

    /// Every page of the list; pages_total and pages_done show the progress
    async fn fetch_pages(
        &self,
        client: &C::Client,
        job: &mut ImportJob,
        list: ImportList,
    ) -> Result<Vec<Value>, Stop> {
        let mut found = Vec::new();
        let mut page = 1;
        loop {
            let path = list.path(&job.discogs_username, page, PAGE_SIZE);
            let data = read(client, &path, list).await?;
            let pagination = pagination(&data)?;
            let total = py_int(get(&pagination, "items")?, 0)?;
            if total > MAX_ITEMS {
                return Err(ImportFailure::TooLarge { items: total, list }.into());
            }
            let total = i32::try_from(total)?;
            match list {
                ImportList::Collection => job.items_total = total,
                ImportList::Wantlist => job.wantlist_items_total = total,
            }
            job.pages_total = i32::try_from(py_int(get(&pagination, "pages")?, 1)?.max(1))?;
            if let Some(page_items) = or_none(get(&data, list.items_key())?) {
                found.extend(items(page_items)?);
            }
            job.pages_done = i32::try_from(page)?;
            self.repository.save_job(job).await?;
            if job.pages_done >= job.pages_total {
                return Ok(found);
            }
            page += 1;
        }
    }

    /// Second phase: the vinyls of the wantlist into the wishlist. This very pressing owned
    /// already is left out; another pressing of a record owned is added and counted. A failure
    /// stops the wantlist only: wantlist_error says why.
    async fn import_wantlist(
        &self,
        job: &mut ImportJob,
        client: &C::Client,
    ) -> Result<(), AppError> {
        job.phase = "wantlist".to_owned();
        job.pages_total = 0;
        job.pages_done = 0;
        self.repository.save_job(job).await?;
        if let Err(stop) = self.import_wants(job, client).await {
            let message = match stop {
                Stop::Import(failure) => failure.to_string(),
                Stop::Unexpected(error) => {
                    tracing::error!("Discogs import {}: wantlist failed: {error}", job.id);
                    UNEXPECTED_WANTLIST_FAILURE.to_owned()
                }
            };
            *job = self.reload(job.id).await?;
            job.wantlist_error = Some(message);
        }
        Ok(())
    }

    async fn import_wants(&self, job: &mut ImportJob, client: &C::Client) -> Result<(), Stop> {
        let items = self.fetch_pages(client, job, ImportList::Wantlist).await?;
        let (releases, skipped) = collect_vinyl_releases(&items)?;
        job.wantlist_vinyl_found = i32::try_from(releases.len())?;
        job.wantlist_other_formats = skipped;
        self.repository.save_job(job).await?;
        // After the collection phase: what it just added counts as owned
        let masters_owned = self.repository.owned_masters(job.user_id).await?;
        for batch in releases.chunks(WRITE_BATCH_SIZE) {
            self.write_wishlist_batch(job, batch, &masters_owned)
                .await?;
        }
        Ok(())
    }

    /// Albums, collection rows, moods and counters of a batch, in one commit
    async fn write_batch(
        &self,
        job: &mut ImportJob,
        collection_id: i32,
        releases: &[CollectedRelease],
        masters_before: &HashSet<String>,
    ) -> Result<(), Stop> {
        let mut unit = self.repository.begin().await?;
        let album_ids = ensure_albums(&mut unit, releases).await?;
        let ids: Vec<i32> = album_ids.values().copied().collect();
        let present = unit.album_ids_in_collection(collection_id, &ids).await?;
        let elsewhere = unit
            .album_ids_in_other_collections(job.user_id, collection_id, &ids)
            .await?;
        for release in releases {
            let Some(&album_id) = album_ids.get(&release.external_id) else {
                continue;
            };
            if !present.contains(&album_id)
                && unit
                    .add_album_with_copies(collection_id, album_id, release.copies)
                    .await?
            {
                job.added += 1;
                job.copies_added += release.copies;
                // Reported in the summary, for the owner to check
                if is_known_work(release, masters_before) {
                    job.other_pressings += 1;
                }
                if elsewhere.contains(&album_id) {
                    job.in_other_collections += 1;
                }
            } else {
                job.already_in_collection += 1;
            }
        }
        unit.save_job(job).await?;
        unit.commit().await?;
        Ok(())
    }

    /// Albums, wishlist rows and counters of a batch of wanted releases, in one commit
    async fn write_wishlist_batch(
        &self,
        job: &mut ImportJob,
        releases: &[CollectedRelease],
        masters_owned: &HashSet<String>,
    ) -> Result<(), Stop> {
        let mut unit = self.repository.begin().await?;
        let album_ids = ensure_albums(&mut unit, releases).await?;
        let source_id = unit.source_id().await?;
        let entity_type_id = unit.album_entity_type_id().await?;
        let ids: Vec<i32> = album_ids.values().copied().collect();
        let owned = unit.owned_album_ids(job.user_id, &ids).await?;
        let external_ids: Vec<String> = releases.iter().map(|r| r.external_id.clone()).collect();
        let listed = unit
            .wishlist_external_ids(job.user_id, source_id, entity_type_id, &external_ids)
            .await?;
        for release in releases {
            let Some(album_id) = album_ids.get(&release.external_id) else {
                continue;
            };
            if owned.contains(album_id) {
                job.wantlist_owned += 1;
                continue;
            }
            let wish = NewWish {
                user_id: job.user_id,
                external_id: &release.external_id,
                entity_type_id,
                external_source_id: source_id,
                title: release.values.title.as_deref(),
                image_url: release.values.image_url.as_deref(),
            };
            if !listed.contains(&release.external_id) && unit.add_to_wishlist(&wish).await? {
                job.wantlist_added += 1;
                if is_known_work(release, masters_owned) {
                    job.wantlist_other_pressings_owned += 1;
                }
            } else {
                job.wantlist_already_in_wishlist += 1;
            }
        }
        unit.save_job(job).await?;
        unit.commit().await?;
        Ok(())
    }

    /// The job as committed
    async fn reload(&self, id: i32) -> Result<ImportJob, AppError> {
        self.repository.job(id).await?.ok_or_else(|| {
            AppError::unexpected(std::io::Error::other(format!(
                "Discogs import {id} no longer exists"
            )))
        })
    }

    async fn describe(&self, job: &ImportJob) -> Result<String, AppError> {
        let (username, collection_name) = self
            .repository
            .import_labels(job.user_id, job.collection_id)
            .await?;
        Ok(describe_import(
            job,
            username.as_deref(),
            collection_name.as_deref(),
        ))
    }
}

/// The base, or "base 2", "base 3"... while the owner already has the name
async fn free_collection_name<U: ImportUnit>(
    unit: &mut U,
    owner_id: i32,
    base: String,
) -> Result<String, AppError> {
    let base: String = base.chars().take(SAVE_ROOM).collect();
    let taken = unit.names_starting_with(owner_id, &base).await?;
    model_name(Some(free_name(base, &taken)))
}

/// Room for " 99999" within the 255 characters of the column
const SAVE_ROOM: usize = 250;

/// The album of every release, created already enriched when missing, with its moods.
/// external id -> album id.
async fn ensure_albums<U: ImportUnit>(
    unit: &mut U,
    releases: &[CollectedRelease],
) -> Result<HashMap<String, i32>, Stop> {
    let source_id = unit.source_id().await?;
    let external_ids: Vec<String> = releases.iter().map(|r| r.external_id.clone()).collect();
    let known = unit.albums_by_external_id(source_id, &external_ids).await?;
    let mut written = HashSet::new();
    for release in releases {
        if !known.contains_key(&release.external_id) {
            unit.insert_album(source_id, &release.external_id, &release.values)
                .await?;
            written.insert(release.external_id.as_str());
        }
    }
    for release in releases {
        if let Some(&(album_id, true)) = known.get(&release.external_id) {
            // Added by a member but not enriched yet: these are the values the enrichment would
            // fetch
            unit.fill_pending_album(album_id, &release.values).await?;
            written.insert(release.external_id.as_str());
        }
    }
    let album_ids: HashMap<String, i32> = unit
        .albums_by_external_id(source_id, &external_ids)
        .await?
        .into_iter()
        .map(|(external_id, (album_id, _))| (external_id, album_id))
        .collect();
    let mut enriched_now: Vec<i32> = written
        .iter()
        .filter_map(|external_id| album_ids.get(*external_id).copied())
        .collect();
    if !enriched_now.is_empty() {
        enriched_now.sort_unstable();
        assign_moods(unit, &enriched_now).await?;
    }
    Ok(album_ids)
}

/// MoodAssignmentService.assign for these albums
async fn assign_moods<U: ImportUnit>(unit: &mut U, album_ids: &[i32]) -> Result<(), Stop> {
    let rules = unit.mood_rules().await?;
    let mood_ids = unit.mood_ids().await?;
    let albums = unit.enriched_tags(album_ids).await?;
    let ids: Vec<i32> = albums.iter().map(|(id, _)| *id).collect();
    let curated = unit.curated(&ids).await?;
    let mut moods = Vec::new();
    for (album_id, tags) in &albums {
        if !curated.contains(album_id) {
            let ids = rule_mood_ids(&tags.styles, &tags.genres, &rules, &mood_ids)?;
            moods.push((*album_id, ids));
        }
    }
    unit.replace_rule_moods(&moods).await?;
    Ok(())
}

fn is_known_work(release: &CollectedRelease, masters: &HashSet<String>) -> bool {
    release
        .values
        .external_master_id
        .as_ref()
        .is_some_and(|master| masters.contains(master))
}

/// A page of the list, or the refusal told to the member
async fn read<A: DiscogsApi>(
    client: &A,
    path: &str,
    list: ImportList,
) -> Result<Value, ImportFailure> {
    match client.get(path).await {
        Err(DiscogsError::AccessDenied(_)) => Err(list.private()),
        Err(DiscogsError::Unavailable(_)) => Err(ImportFailure::Unavailable),
        Ok(None | Some(Value::Null)) => Err(ImportFailure::UserNotFound),
        Ok(Some(data)) => Ok(data),
    }
}

/// `data.get("pagination") or {}`
fn pagination(data: &Value) -> Result<Value, Shape> {
    Ok(or_none(get(data, "pagination")?)
        .cloned()
        .unwrap_or_else(|| Value::Object(serde_json::Map::new())))
}

/// `int((data.get("pagination") or {}).get("items") or 0)`
fn items_count(data: &Value) -> Result<i64, Shape> {
    py_int(get(&pagination(data)?, "items")?, 0)
}

/// raise_for_preview: a bad name or a private collection is the member's to fix
fn preview_error(failure: ImportFailure) -> AppError {
    let mut details = serde_json::Map::new();
    details.insert("reason".to_owned(), Value::from(failure.reason()));
    if failure == ImportFailure::Unavailable {
        AppError::ExternalService {
            message: failure.to_string(),
            details,
        }
    } else {
        AppError::InvalidInputDetails {
            message: failure.to_string(),
            details,
        }
    }
}

/// Same scope as the search, which lists the Discogs format "Vinyl" only
fn is_vinyl(basic: &Value) -> Result<bool, Shape> {
    let Some(formats) = or_none(get(basic, "formats")?) else {
        return Ok(false);
    };
    for format in items(formats)? {
        if format.is_object()
            && get(&format, "name")?.is_some_and(|name| py_eq(name, &Value::from("Vinyl")))
        {
            return Ok(true);
        }
    }
    Ok(false)
}

/// The id of a release: a positive int, a bool counting as one as in Python
fn release_id(value: Option<&Value>) -> Option<String> {
    match value? {
        Value::Bool(true) => Some("True".to_owned()),
        Value::Number(number) => match (number.as_i64(), number.as_u64()) {
            (Some(id), _) if id > 0 => Some(id.to_string()),
            (None, Some(id)) => Some(id.to_string()),
            _ => None,
        },
        _ => None,
    }
}

/// Album columns from the basic_information of an item: a release without its country, its
/// cover the one of the item
fn parse_collection_release(basic: &Value) -> Result<ReleaseValues, Shape> {
    let mut values = parse_release(basic)?;
    values.image_url = match get(basic, "cover_image")? {
        Some(Value::String(cover))
            if is_discogs_image(cover) && cover.chars().count() <= IMAGE_URL_MAX_LENGTH =>
        {
            Some(cover.clone())
        }
        _ => None,
    };
    Ok(values)
}

/// The vinyl releases of the items, in their order, and the number of items left out. Owning
/// a release twice gives two items: two copies of one album.
pub fn collect_vinyl_releases(items: &[Value]) -> Result<(Vec<CollectedRelease>, i32), Shape> {
    let mut releases: Vec<CollectedRelease> = Vec::new();
    let mut positions: HashMap<String, usize> = HashMap::new();
    let mut skipped = 0;
    let empty = Value::Object(serde_json::Map::new());
    for item in items {
        let basic = or_none(get(item, "basic_information")?).unwrap_or(&empty);
        let id = match or_none(get(basic, "id")?) {
            Some(id) => Some(id),
            None => get(item, "id")?,
        };
        let Some(external_id) = release_id(id) else {
            skipped += 1;
            continue;
        };
        if !is_vinyl(basic)? {
            skipped += 1;
            continue;
        }
        match positions.get(&external_id) {
            Some(&position) => releases[position].copies += 1,
            None => {
                positions.insert(external_id.clone(), releases.len());
                releases.push(CollectedRelease {
                    values: parse_collection_release(basic)?,
                    external_id,
                    copies: 1,
                });
            }
        }
    }
    Ok((releases, skipped))
}

/// Who imports what into which collection, for the logs. Names quoted: members type them.
pub fn describe_import(
    job: &ImportJob,
    username: Option<&str>,
    collection_name: Option<&str>,
) -> String {
    let repr = |text: Option<&str>| text.map_or_else(|| "None".to_owned(), python_repr);
    let target = if job.created_collection {
        "new collection"
    } else {
        "collection"
    };
    let saved = job
        .saved_copy_name
        .as_deref()
        .map(|name| format!(", saved first as {}", python_repr(name)))
        .unwrap_or_default();
    let collection_id = job
        .collection_id
        .map_or_else(|| "None".to_owned(), |id| id.to_string());
    format!(
        "Discogs import {}: user {} imports Discogs user {} into {target} {} (id {collection_id}){saved}",
        job.id,
        repr(username),
        python_repr(&job.discogs_username),
        repr(collection_name),
    )
}

fn log_summary(description: &str, job: &ImportJob) {
    tracing::info!(
        "Activity: {description}: done, {} vinyls found, {} added ({} copies), {} already there, \
         {} other pressings, {} in other collections, {} other formats skipped",
        job.vinyl_found,
        job.added,
        job.copies_added,
        job.already_in_collection,
        job.other_pressings,
        job.in_other_collections,
        job.other_formats,
    );
    if !job.include_wantlist {
        return;
    }
    match &job.wantlist_error {
        Some(error) => tracing::info!("Activity: {description}: wantlist not imported, {error}"),
        None => tracing::info!(
            "Activity: {description}: wantlist {} vinyls found, {} added to the wishlist, {} \
             already there, {} owned, {} other pressings owned, {} other formats skipped",
            job.wantlist_vinyl_found,
            job.wantlist_added,
            job.wantlist_already_in_wishlist,
            job.wantlist_owned,
            job.wantlist_other_pressings_owned,
            job.wantlist_other_formats,
        ),
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn vinyl_releases_are_collected_in_order_with_their_copies() {
        let vinyl = |id: Value| {
            json!({"basic_information": {"id": id, "title": "T", "formats": [{"name": "Vinyl"}],
                   "cover_image": "https://i.discogs.com/a.jpg"}})
        };
        let items = vec![
            vinyl(json!(5)),
            json!({"basic_information": {"id": 6, "formats": [{"name": "CD"}]}}),
            vinyl(json!(4)),
            vinyl(json!(5)),
            // No id in basic_information: the id of the item
            json!({"id": 7, "basic_information": {"formats": [{"name": "Vinyl"}]}}),
            vinyl(json!(-1)),
            vinyl(json!(2.0)),
        ];
        let (releases, skipped) = collect_vinyl_releases(&items).unwrap();
        let found: Vec<(&str, i32)> = releases
            .iter()
            .map(|release| (release.external_id.as_str(), release.copies))
            .collect();
        assert_eq!(found, [("5", 2), ("4", 1), ("7", 1)]);
        assert_eq!(skipped, 3);
        assert_eq!(
            releases[0].values.image_url.as_deref(),
            Some("https://i.discogs.com/a.jpg")
        );
        assert_eq!(releases[2].values.image_url, None);
        // An item that is not an object is the AttributeError of Python
        assert!(collect_vinyl_releases(&[json!("text")]).is_err());
    }

    #[test]
    fn an_import_is_described_with_quoted_names() {
        let job = ImportJob {
            id: 3,
            user_id: 1,
            collection_id: None,
            discogs_username: "dj's".to_owned(),
            saved_copy_collection_id: Some(9),
            saved_copy_name: Some("SAVE Jazz (2026-12-08)".to_owned()),
            created_collection: false,
            status: QUEUED.to_owned(),
            pages_total: 0,
            pages_done: 0,
            items_total: 0,
            vinyl_found: 0,
            other_formats: 0,
            added: 0,
            copies_added: 0,
            already_in_collection: 0,
            other_pressings: 0,
            in_other_collections: 0,
            include_wantlist: false,
            phase: "collection".to_owned(),
            wantlist_items_total: 0,
            wantlist_vinyl_found: 0,
            wantlist_other_formats: 0,
            wantlist_added: 0,
            wantlist_already_in_wishlist: 0,
            wantlist_owned: 0,
            wantlist_other_pressings_owned: 0,
            wantlist_error: None,
            error_message: None,
            created_at: OffsetDateTime::UNIX_EPOCH,
            updated_at: OffsetDateTime::UNIX_EPOCH,
            finished_at: None,
        };
        assert_eq!(
            describe_import(&job, Some("alice"), None),
            "Discogs import 3: user 'alice' imports Discogs user \"dj's\" into collection None \
             (id None), saved first as 'SAVE Jazz (2026-12-08)'"
        );
    }
}
