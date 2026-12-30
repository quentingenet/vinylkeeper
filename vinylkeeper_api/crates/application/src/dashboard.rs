//! The dashboard (app/services/dashboard_service.py): the member's records by era, genre, mood and
//! pressing. The eras, genres and moods are counted as Spinning now counts them.

use std::collections::HashMap;
use std::future::Future;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use time::{Date, OffsetDateTime};
use vinylkeeper_domain::discogs::EntityKind;
use vinylkeeper_domain::spinning::{CollectionRef, EraCount, LabelCount, SpinningScope};
use vinylkeeper_domain::user::Currency;

use crate::error::AppError;
use crate::spinning_now::SpinningNowRepository;

/// Originals are pressed the year of their work or earlier; the total counts every pressing
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PressingCounts {
    pub originals: i64,
    pub reissues: i64,
    pub total: i64,
}

/// A collection of the member that holds albums, with how many
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StatsCollection {
    pub id: i32,
    pub name: String,
    pub albums: i64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Breakdown {
    pub collection_id: Option<i32>,
    pub collections: Vec<CollectionRef>,
    pub albums_total: i64,
    pub eras: Vec<EraCount>,
    pub genres: Vec<LabelCount>,
    pub moods: Vec<LabelCount>,
    pub pressings: PressingCounts,
    pub countries: Vec<LabelCount>,
    pub formats: Vec<LabelCount>,
}

/// How long the stats of a member are served again without being read, in each process of the
/// Python backend as here
const STATS_CACHE_TTL: Duration = Duration::from_secs(30);

/// The recent albums of the mosaic
const RECENT_ALBUMS: i64 = 12;

/// A member re-evaluates their collections once per window at most: each re-evaluation spends
/// the Discogs quota shared with the live search
const VALUE_REFRESHES_PER_WINDOW: usize = 1;

/// The pace of the Discogs price requests, for the time a queue takes
const PRICE_REQUEST_SECONDS: f64 = 2.0;

/// PRICE_MAX_AGE_DAYS and PRICE_REFRESH_INTERVAL_DAYS
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PricePolicy {
    /// Age past which a re-evaluation asks Discogs a price again
    pub max_age_days: i32,
    /// Days between two re-evaluations of a member
    pub refresh_interval_days: i32,
}

/// The Discogs suggested prices (EUR) of the member's pressings, each copy counted. A pressing kept
/// in two collections counts once, with its most copies; saved copies are left out.
#[derive(Debug, Clone, PartialEq)]
pub struct CollectionValue {
    pub records: i64,
    pub priced: i64,
    /// Every copy priced Very Good, Very Good Plus, Near Mint
    pub low: f64,
    pub average: f64,
    pub high: f64,
    pub unconfirmed: i64,
    /// When the latest price was fetched
    pub estimated_at: Option<OffsetDateTime>,
    /// Pressings queued for a re-evaluation
    pub pending: i64,
}

/// Dollars for one euro, the ECB reference rate
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct UsdRate {
    pub rate: f64,
    pub published_on: Date,
}

/// Low, average and high in one currency, rounded to the cent
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Amounts {
    pub currency: Currency,
    pub low: f64,
    pub average: f64,
    pub high: f64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ValueReport {
    /// None when every collection is counted
    pub collection_id: Option<i32>,
    pub collections: Vec<CollectionRef>,
    /// The member's currency, EUR while no rate is known
    pub currency: Currency,
    /// EUR, then USD once a rate is known
    pub amounts: Vec<Amounts>,
    pub usd: Option<UsdRate>,
    pub value: CollectionValue,
    /// Of every collection of the member, whatever the one shown
    pub refresh_pending: i64,
    pub refreshable: i64,
    pub refreshes_left: i64,
    pub next_refresh_at: Option<OffsetDateTime>,
    pub policy: PricePolicy,
}

/// What a re-evaluation queued
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RefreshQueued {
    pub requested: i64,
    pub pending: i64,
    pub estimated_seconds: i64,
}

/// The member's own counts: records are works per collection (a record kept in two collections
/// counts in both), saved copies left out
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MemberCounts {
    pub albums: i64,
    pub artists: i64,
    pub collections: i64,
    pub public_collections: i64,
}

/// Counts of the whole site
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SiteCounts {
    pub albums: i64,
    pub artists: i64,
    /// Valid places, and those of them moderated
    pub places: i64,
    pub moderated_places: i64,
    /// Public collections holding an album or an artist
    pub public_collections: i64,
}

/// An album or an artist as it came into a collection, the latest change first
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Addition {
    pub id: i32,
    pub title: Option<String>,
    pub username: String,
    pub updated_at: OffsetDateTime,
    pub image_url: Option<String>,
    pub external_id: String,
}

/// An addition shown on the dashboard
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LatestAddition {
    pub id: i32,
    pub name: String,
    /// "You" for the member's own latest album or artist
    pub username: String,
    pub created_at: OffsetDateTime,
    pub kind: EntityKind,
    pub image_url: Option<String>,
    pub external_id: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DashboardStats {
    pub member: MemberCounts,
    pub site: SiteCounts,
    pub latest_album: Option<LatestAddition>,
    pub latest_artist: Option<LatestAddition>,
    /// One album per work, the work of the latest album left out
    pub recent_albums: Vec<LatestAddition>,
}

/// The pressings are counted once each, however many collections of the member hold them
pub trait DashboardRepository: Send + Sync {
    fn member_counts(
        &self,
        member_id: i32,
    ) -> impl Future<Output = Result<MemberCounts, AppError>> + Send;

    fn site_counts(&self) -> impl Future<Output = Result<SiteCounts, AppError>> + Send;

    /// The album of the collection row changed last, none of a member blocked by or blocking the
    /// viewer
    fn latest_album(
        &self,
        viewer_id: i32,
    ) -> impl Future<Output = Result<Option<Addition>, AppError>> + Send;

    fn latest_artist(
        &self,
        viewer_id: i32,
    ) -> impl Future<Output = Result<Option<Addition>, AppError>> + Send;

    /// The albums changed last, one per work, without the work of the album given, none of a
    /// member blocked by or blocking the viewer
    fn recent_albums(
        &self,
        viewer_id: i32,
        without_work_of: Option<i32>,
        limit: i64,
    ) -> impl Future<Output = Result<Vec<Addition>, AppError>> + Send;

    fn value(
        &self,
        member_id: i32,
        scope: &[i32],
    ) -> impl Future<Output = Result<CollectionValue, AppError>> + Send;

    fn usd_rate(&self) -> impl Future<Output = Result<Option<UsdRate>, AppError>> + Send;

    /// Discogs pressings of the member, saved copies left out, without a price or with one older
    /// than the age given, and not queued yet
    fn refreshable_albums(
        &self,
        member_id: i32,
        max_age_days: i32,
    ) -> impl Future<Output = Result<Vec<i32>, AppError>> + Send;

    /// When the member re-evaluated within the last days given, oldest first
    fn recent_refreshes(
        &self,
        member_id: i32,
        window_days: i32,
    ) -> impl Future<Output = Result<Vec<OffsetDateTime>, AppError>> + Send;

    /// Queues the pressings, one already queued keeping its place, and records the re-evaluation
    /// when something was queued. Returns how many were queued.
    fn queue_refresh(
        &self,
        member_id: i32,
        album_ids: &[i32],
    ) -> impl Future<Output = Result<i64, AppError>> + Send;

    /// The member's collections holding albums, saved copies left out, by name
    fn stats_collections(
        &self,
        member_id: i32,
    ) -> impl Future<Output = Result<Vec<StatsCollection>, AppError>> + Send;

    fn pressing_counts(
        &self,
        member_id: i32,
        scope: &[i32],
    ) -> impl Future<Output = Result<PressingCounts, AppError>> + Send;

    /// The most frequent first, eight at most
    fn pressing_countries(
        &self,
        member_id: i32,
        scope: &[i32],
    ) -> impl Future<Output = Result<Vec<LabelCount>, AppError>> + Send;

    /// The most frequent first, eight at most, without the formats that tell nothing
    fn pressing_formats(
        &self,
        member_id: i32,
        scope: &[i32],
    ) -> impl Future<Output = Result<Vec<LabelCount>, AppError>> + Send;
}

/// round(value, 2) of Python: the exact binary value rounded half to even, as the formatting does
pub(crate) fn round_cents(value: f64) -> f64 {
    format!("{value:.2}").parse().unwrap_or(value)
}

/// LatestAddition requires a name: an album or an artist without title fails the response, a bare
/// 500 in Python
fn shown(addition: Addition, kind: EntityKind) -> Result<LatestAddition, AppError> {
    let name = addition.title.ok_or_else(|| {
        AppError::unexpected(std::io::Error::other(format!(
            "validation failed: {} {} has no title",
            kind.name(),
            addition.id
        )))
    })?;
    Ok(LatestAddition {
        id: addition.id,
        name,
        username: addition.username,
        created_at: addition.updated_at,
        kind,
        image_url: addition.image_url,
        external_id: addition.external_id,
    })
}

pub struct DashboardService<D, S> {
    dashboard: D,
    spinning: S,
    policy: PricePolicy,
    stats_cache: Mutex<HashMap<i32, (DashboardStats, Instant)>>,
}

impl<D: DashboardRepository, S: SpinningNowRepository> DashboardService<D, S> {
    pub fn new(dashboard: D, spinning: S, policy: PricePolicy) -> Self {
        Self {
            dashboard,
            spinning,
            policy,
            stats_cache: Mutex::new(HashMap::new()),
        }
    }

    /// Served from the cache for 30 seconds after being read: a member sees their own change
    /// late, as with Python
    pub async fn stats(&self, member_id: i32, username: &str) -> Result<DashboardStats, AppError> {
        if let Some(stats) = self.cached_stats(member_id) {
            return Ok(stats);
        }
        let dashboard = &self.dashboard;
        let member = dashboard.member_counts(member_id).await?;
        let site = dashboard.site_counts().await?;
        let latest_album = dashboard.latest_album(member_id).await?;
        let latest_artist = dashboard.latest_artist(member_id).await?;
        let without = latest_album.as_ref().map(|album| album.id);
        let recent = dashboard
            .recent_albums(member_id, without, RECENT_ALBUMS)
            .await?;
        let own = |addition: Addition, kind| {
            let mut shown = shown(addition, kind)?;
            if shown.username == username {
                shown.username = "You".to_owned();
            }
            Ok::<_, AppError>(shown)
        };
        let stats = DashboardStats {
            member,
            site,
            latest_album: latest_album
                .map(|album| own(album, EntityKind::Album))
                .transpose()?,
            latest_artist: latest_artist
                .map(|artist| own(artist, EntityKind::Artist))
                .transpose()?,
            recent_albums: recent
                .into_iter()
                .map(|album| shown(album, EntityKind::Album))
                .collect::<Result<_, _>>()?,
        };
        self.stats_cache
            .lock()
            .map_err(|_| AppError::unexpected(std::io::Error::other("stats cache poisoned")))?
            .insert(member_id, (stats.clone(), Instant::now() + STATS_CACHE_TTL));
        Ok(stats)
    }

    /// One collection (the largest by default) or all of them, in EUR and in USD: prices are
    /// stored in EUR and converted at the last ECB rate
    pub async fn value(
        &self,
        member_id: i32,
        currency: Currency,
        collection_id: Option<i64>,
        all_collections: bool,
    ) -> Result<ValueReport, AppError> {
        let collections = self.dashboard.stats_collections(member_id).await?;
        let chosen = if all_collections || collections.is_empty() {
            None
        } else {
            Some(match collection_id {
                // The largest, the first by name on a tie
                None => collections
                    .iter()
                    .min_by(|a, b| b.albums.cmp(&a.albums).then_with(|| a.name.cmp(&b.name)))
                    .map(|collection| collection.id)
                    .unwrap_or_default(),
                Some(id) => collections
                    .iter()
                    .find(|collection| i64::from(collection.id) == id)
                    .map(|collection| collection.id)
                    .ok_or(AppError::ResourceNotFound {
                        resource: "Collection",
                        id,
                    })?,
            })
        };
        let scope: Vec<i32> = chosen.into_iter().collect();
        let value = self.dashboard.value(member_id, &scope).await?;
        // A re-evaluation covers every collection, whatever the one shown
        let refresh_pending = if scope.is_empty() {
            value.pending
        } else {
            self.dashboard.value(member_id, &[]).await?.pending
        };
        let refreshable = self
            .dashboard
            .refreshable_albums(member_id, self.policy.max_age_days)
            .await?;
        let (refreshes_left, next_refresh_at) = self.refresh_allowance(member_id).await?;
        let usd = self.dashboard.usd_rate().await?;
        let mut amounts = vec![Amounts {
            currency: Currency::Eur,
            low: round_cents(value.low),
            average: round_cents(value.average),
            high: round_cents(value.high),
        }];
        // No rate yet: EUR only rather than a made-up conversion
        if let Some(usd) = usd {
            amounts.push(Amounts {
                currency: Currency::Usd,
                low: round_cents(value.low * usd.rate),
                average: round_cents(value.average * usd.rate),
                high: round_cents(value.high * usd.rate),
            });
        }
        Ok(ValueReport {
            collection_id: chosen,
            collections: collections
                .into_iter()
                .map(|collection| CollectionRef {
                    id: collection.id,
                    name: collection.name,
                })
                .collect(),
            currency: if usd.is_some() {
                currency
            } else {
                Currency::Eur
            },
            amounts,
            usd,
            value,
            refresh_pending,
            refreshable: refreshable.len() as i64,
            refreshes_left,
            next_refresh_at,
            policy: self.policy,
        })
    }

    /// Queues every pressing whose price is missing or too old, whatever the collection shown,
    /// once per window at most. Prices already fresh: nothing queued, the allowance not spent.
    pub async fn refresh_value(&self, member_id: i32) -> Result<RefreshQueued, AppError> {
        let (left, next_refresh_at) = self.refresh_allowance(member_id).await?;
        if left == 0
            && let Some(next_refresh_at) = next_refresh_at
        {
            return Err(AppError::RefreshQuotaExceeded { next_refresh_at });
        }
        let album_ids = self
            .dashboard
            .refreshable_albums(member_id, self.policy.max_age_days)
            .await?;
        let requested = self.dashboard.queue_refresh(member_id, &album_ids).await?;
        let pending = self.dashboard.value(member_id, &[]).await?.pending;
        Ok(RefreshQueued {
            requested,
            pending,
            estimated_seconds: (pending as f64 * PRICE_REQUEST_SECONDS).round_ties_even() as i64,
        })
    }

    /// Re-evaluations left in the window, and when the next one is allowed if none is left
    async fn refresh_allowance(
        &self,
        member_id: i32,
    ) -> Result<(i64, Option<OffsetDateTime>), AppError> {
        let window_days = self.policy.refresh_interval_days;
        let recent = self
            .dashboard
            .recent_refreshes(member_id, window_days)
            .await?;
        let left = VALUE_REFRESHES_PER_WINDOW.saturating_sub(recent.len());
        let next = (left == 0)
            .then(|| recent[recent.len() - VALUE_REFRESHES_PER_WINDOW])
            .map(|oldest_counted| oldest_counted + time::Duration::days(i64::from(window_days)));
        Ok((left as i64, next))
    }

    fn cached_stats(&self, member_id: i32) -> Option<DashboardStats> {
        let cache = self.stats_cache.lock().ok()?;
        let (stats, expires) = cache.get(&member_id)?;
        (Instant::now() < *expires).then(|| stats.clone())
    }

    /// The records of the member, or of one of their collections. Someone else's collection, a
    /// saved copy or an empty one has nothing to tell: a 404.
    pub async fn breakdown(
        &self,
        member_id: i32,
        collection_id: Option<i64>,
    ) -> Result<Breakdown, AppError> {
        let collections = self.dashboard.stats_collections(member_id).await?;
        let collection_id = match collection_id {
            None => None,
            Some(id) => Some(
                collections
                    .iter()
                    .find(|collection| i64::from(collection.id) == id)
                    .map(|collection| collection.id)
                    .ok_or(AppError::ResourceNotFound {
                        resource: "Collection",
                        id,
                    })?,
            ),
        };
        let scope: Vec<i32> = collection_id.into_iter().collect();
        let (dashboard, spinning) = (&self.dashboard, &self.spinning);
        let moods = spinning
            .moods(member_id, SpinningScope::Mine, &scope)
            .await?
            .into_iter()
            .map(|mood| LabelCount {
                label: mood.name,
                count: mood.count,
            })
            .collect();
        Ok(Breakdown {
            collection_id,
            albums_total: spinning
                .count_albums(member_id, SpinningScope::Mine, &scope)
                .await?,
            eras: spinning
                .eras(member_id, SpinningScope::Mine, &scope)
                .await?,
            genres: spinning
                .genres(member_id, SpinningScope::Mine, &scope)
                .await?,
            moods,
            pressings: dashboard.pressing_counts(member_id, &scope).await?,
            countries: dashboard.pressing_countries(member_id, &scope).await?,
            formats: dashboard.pressing_formats(member_id, &scope).await?,
            collections: collections
                .into_iter()
                .map(|collection| CollectionRef {
                    id: collection.id,
                    name: collection.name,
                })
                .collect(),
        })
    }
}
