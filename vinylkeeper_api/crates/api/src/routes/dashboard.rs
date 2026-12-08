//! The routes of app/endpoints/dashboard.py

use axum::Json;
use axum::extract::State;
use serde::Serialize;
use serde_json::Value;
use time::OffsetDateTime;
use vinylkeeper_application::activity;
use vinylkeeper_application::dashboard::{
    Amounts, Breakdown, DashboardStats, LatestAddition, RefreshQueued, ValueReport,
};
use vinylkeeper_application::error::AppError;
use vinylkeeper_domain::spinning::LabelCount;
use vinylkeeper_domain::text::python_str_datetime;

use crate::cookies::SetCookies;
use crate::error::ApiError;
use crate::json::{
    serialize_datetime, serialize_float, serialize_optional_datetime, serialize_optional_float,
};
use crate::query::QueryParams;
use crate::routes::spinning_now::CollectionRefResponse;
use crate::session::CurrentMember;
use crate::state::AppState;

/// LatestAddition
#[derive(Serialize)]
struct AdditionResponse {
    id: i32,
    name: String,
    username: String,
    #[serde(serialize_with = "serialize_datetime")]
    created_at: OffsetDateTime,
    #[serde(rename = "type")]
    kind: &'static str,
    image_url: Option<String>,
    external_id: String,
}

impl From<LatestAddition> for AdditionResponse {
    fn from(addition: LatestAddition) -> Self {
        Self {
            id: addition.id,
            name: addition.name,
            username: addition.username,
            created_at: addition.created_at,
            kind: addition.kind.name(),
            image_url: addition.image_url,
            external_id: addition.external_id,
        }
    }
}

/// DashboardStatsResponse
#[derive(Serialize)]
pub struct StatsResponse {
    user_albums_total: i64,
    user_artists_total: i64,
    user_collections_total: i64,
    user_public_collections_total: i64,
    global_albums_total: i64,
    global_artists_total: i64,
    global_places_total: i64,
    moderated_places_total: i64,
    public_collections_total: i64,
    latest_album: Option<AdditionResponse>,
    latest_artist: Option<AdditionResponse>,
    recent_albums: Vec<AdditionResponse>,
}

impl From<DashboardStats> for StatsResponse {
    fn from(stats: DashboardStats) -> Self {
        let (member, site) = (stats.member, stats.site);
        Self {
            user_albums_total: member.albums,
            user_artists_total: member.artists,
            user_collections_total: member.collections,
            user_public_collections_total: member.public_collections,
            global_albums_total: site.albums,
            global_artists_total: site.artists,
            global_places_total: site.places,
            moderated_places_total: site.moderated_places,
            public_collections_total: site.public_collections,
            latest_album: stats.latest_album.map(Into::into),
            latest_artist: stats.latest_artist.map(Into::into),
            recent_albums: stats.recent_albums.into_iter().map(Into::into).collect(),
        }
    }
}

/// ValueAmounts
#[derive(Serialize)]
struct AmountsResponse {
    currency: &'static str,
    #[serde(serialize_with = "serialize_float")]
    low: f64,
    #[serde(serialize_with = "serialize_float")]
    average: f64,
    #[serde(serialize_with = "serialize_float")]
    high: f64,
}

impl From<Amounts> for AmountsResponse {
    fn from(amounts: Amounts) -> Self {
        Self {
            currency: amounts.currency.code(),
            low: amounts.low,
            average: amounts.average,
            high: amounts.high,
        }
    }
}

/// CollectionValueResponse
#[derive(Serialize)]
pub struct ValueResponse {
    collection_id: Option<i32>,
    collections: Vec<CollectionRefResponse>,
    currency: &'static str,
    amounts: Vec<AmountsResponse>,
    #[serde(serialize_with = "serialize_optional_float")]
    usd_rate: Option<f64>,
    /// YYYY-MM-DD
    rate_date: Option<String>,
    records_total: i64,
    records_priced: i64,
    pressings_to_confirm: i64,
    #[serde(serialize_with = "serialize_optional_datetime")]
    estimated_at: Option<OffsetDateTime>,
    refresh_pending: i64,
    refreshable: i64,
    refreshes_left: i64,
    #[serde(serialize_with = "serialize_optional_datetime")]
    next_refresh_at: Option<OffsetDateTime>,
    refresh_interval_days: i32,
    price_max_age_days: i32,
}

impl From<ValueReport> for ValueResponse {
    fn from(report: ValueReport) -> Self {
        let value = report.value;
        Self {
            collection_id: report.collection_id,
            collections: report
                .collections
                .into_iter()
                .map(|collection| CollectionRefResponse {
                    id: collection.id,
                    name: collection.name,
                })
                .collect(),
            currency: report.currency.code(),
            amounts: report.amounts.into_iter().map(Into::into).collect(),
            usd_rate: report.usd.map(|usd| usd.rate),
            rate_date: report.usd.map(|usd| usd.published_on.to_string()),
            records_total: value.records,
            records_priced: value.priced,
            pressings_to_confirm: value.unconfirmed,
            estimated_at: value.estimated_at,
            refresh_pending: report.refresh_pending,
            refreshable: report.refreshable,
            refreshes_left: report.refreshes_left,
            next_refresh_at: report.next_refresh_at,
            refresh_interval_days: report.policy.refresh_interval_days,
            price_max_age_days: report.policy.max_age_days,
        }
    }
}

/// ValueRefreshResponse
#[derive(Serialize)]
pub struct RefreshResponse {
    requested: i64,
    pending: i64,
    estimated_seconds: i64,
}

impl From<RefreshQueued> for RefreshResponse {
    fn from(queued: RefreshQueued) -> Self {
        Self {
            requested: queued.requested,
            pending: queued.pending,
            estimated_seconds: queued.estimated_seconds,
        }
    }
}

/// BreakdownEntry
#[derive(Serialize)]
struct EntryResponse {
    label: String,
    count: i64,
}

/// EraEntry
#[derive(Serialize)]
struct EraResponse {
    decade: i32,
    count: i64,
}

/// PressingsBreakdown
#[derive(Serialize)]
struct PressingsResponse {
    originals: i64,
    reissues: i64,
    unknown: i64,
    countries: Vec<EntryResponse>,
    formats: Vec<EntryResponse>,
}

/// CollectionBreakdownResponse
#[derive(Serialize)]
pub struct BreakdownResponse {
    collection_id: Option<i32>,
    collections: Vec<CollectionRefResponse>,
    albums_total: i64,
    eras: Vec<EraResponse>,
    genres: Vec<EntryResponse>,
    moods: Vec<EntryResponse>,
    pressings: PressingsResponse,
}

fn entries(counts: Vec<LabelCount>) -> Vec<EntryResponse> {
    counts
        .into_iter()
        .map(|entry| EntryResponse {
            label: entry.label,
            count: entry.count,
        })
        .collect()
}

impl From<Breakdown> for BreakdownResponse {
    fn from(breakdown: Breakdown) -> Self {
        let pressings = breakdown.pressings;
        Self {
            collection_id: breakdown.collection_id,
            collections: breakdown
                .collections
                .into_iter()
                .map(|collection| CollectionRefResponse {
                    id: collection.id,
                    name: collection.name,
                })
                .collect(),
            albums_total: breakdown.albums_total,
            eras: breakdown
                .eras
                .into_iter()
                .map(|era| EraResponse {
                    decade: era.decade,
                    count: era.count,
                })
                .collect(),
            genres: entries(breakdown.genres),
            moods: entries(breakdown.moods),
            pressings: PressingsResponse {
                originals: pressings.originals,
                reissues: pressings.reissues,
                unknown: pressings.total - pressings.originals - pressings.reissues,
                countries: entries(breakdown.countries),
                formats: entries(breakdown.formats),
            },
        }
    }
}

pub async fn stats(
    session: CurrentMember,
    State(state): State<AppState>,
) -> Result<(SetCookies, Json<StatsResponse>), ApiError> {
    let member = &session.member;
    let stats = state.dashboard.stats(member.id, &member.username).await?;
    Ok((session.cookie, Json(stats.into())))
}

pub async fn breakdown(
    session: CurrentMember,
    params: QueryParams,
    State(state): State<AppState>,
) -> Result<(SetCookies, Json<BreakdownResponse>), ApiError> {
    let collection_id = params.optional_int("collection_id", 1..=i64::MAX)?;
    let breakdown = state
        .dashboard
        .breakdown(session.member.id, collection_id)
        .await?;
    Ok((session.cookie, Json(breakdown.into())))
}

/// The largest collection unless one or all are asked
pub async fn value(
    session: CurrentMember,
    params: QueryParams,
    State(state): State<AppState>,
) -> Result<(SetCookies, Json<ValueResponse>), ApiError> {
    let collection_id = params.optional_int("collection_id", 1..=i64::MAX)?;
    let all_collections = match params.text("all") {
        None => false,
        Some(text) => crate::lax::bool_value(&Value::String(text.to_owned()))
            .ok_or_else(ApiError::validation)?,
    };
    let member = &session.member;
    let report = state
        .dashboard
        .value(
            member.id,
            member.preferred_currency,
            collection_id,
            all_collections,
        )
        .await?;
    Ok((session.cookie, Json(report.into())))
}

/// Queues the prices to ask again, then works through the queue once the response is sent
pub async fn refresh_value(
    session: CurrentMember,
    State(state): State<AppState>,
) -> Result<(SetCookies, Json<RefreshResponse>), ApiError> {
    let member = &session.member;
    let queued = match state.dashboard.refresh_value(member.id).await {
        Ok(queued) => queued,
        Err(AppError::RefreshQuotaExceeded { next_refresh_at }) => {
            activity!(
                member.username,
                "asked a collection value re-evaluation, refused until {}",
                python_str_datetime(&next_refresh_at)
            );
            return Err(AppError::RefreshQuotaExceeded { next_refresh_at }.into());
        }
        Err(error) => return Err(error.into()),
    };
    let fresh = if queued.requested > 0 {
        ""
    } else {
        " (prices already fresh, allowance not spent)"
    };
    activity!(
        member.username,
        "re-evaluates the value of their collections, {} pressing(s) queued, {} waiting{fresh}",
        queued.requested,
        queued.pending
    );
    if queued.pending > 0 {
        crate::background::price_requests(&state);
    }
    Ok((session.cookie, Json(queued.into())))
}
