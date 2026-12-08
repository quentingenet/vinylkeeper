//! GET /api/vk-admin/discogs-usage of app/endpoints/admin.py

use axum::Json;
use axum::extract::State;
use serde::Serialize;
use time::OffsetDateTime;
use vinylkeeper_domain::discogs_usage::{FLUSH_INTERVAL_SECONDS, UsageReport, UsageTotals};

use crate::cookies::SetCookies;
use crate::error::ApiError;
use crate::json::serialize_datetime;
use crate::session::AdminMember;
use crate::state::AppState;

/// UsageTotals
#[derive(Serialize)]
struct TotalsResponse {
    calls: i64,
    rate_limited: i64,
    capacity: i64,
}

impl From<UsageTotals> for TotalsResponse {
    fn from(totals: UsageTotals) -> Self {
        Self {
            calls: totals.calls,
            rate_limited: totals.rate_limited,
            capacity: totals.capacity,
        }
    }
}

/// SourceUsage
#[derive(Serialize)]
struct SourceResponse {
    source: String,
    calls_current_hour: i64,
    calls_last_24_hours: i64,
    rate_limited_last_24_hours: i64,
}

/// HourUsage
#[derive(Serialize)]
struct HourResponse {
    #[serde(serialize_with = "serialize_datetime")]
    hour: OffsetDateTime,
    calls: i64,
    rate_limited: i64,
}

/// DiscogsUsageResponse
#[derive(Serialize)]
pub struct UsageResponse {
    current_hour: TotalsResponse,
    last_24_hours: TotalsResponse,
    by_source: Vec<SourceResponse>,
    hours: Vec<HourResponse>,
    lowest_remaining: Option<i64>,
    delay_seconds: i64,
}

impl From<UsageReport> for UsageResponse {
    fn from(report: UsageReport) -> Self {
        Self {
            current_hour: report.current_hour.into(),
            last_24_hours: report.last_24_hours.into(),
            by_source: report
                .by_source
                .into_iter()
                .map(|source| SourceResponse {
                    source: source.source,
                    calls_current_hour: source.calls_current_hour,
                    calls_last_24_hours: source.calls_last_24_hours,
                    rate_limited_last_24_hours: source.rate_limited_last_24_hours,
                })
                .collect(),
            hours: report
                .hours
                .into_iter()
                .map(|hour| HourResponse {
                    hour: hour.hour,
                    calls: hour.calls,
                    rate_limited: hour.rate_limited,
                })
                .collect(),
            lowest_remaining: report.lowest_remaining,
            delay_seconds: FLUSH_INTERVAL_SECONDS,
        }
    }
}

/// Calls of the current hour and of the last 24 hours, per source
pub async fn usage(
    admin: AdminMember,
    State(state): State<AppState>,
) -> Result<(SetCookies, Json<UsageResponse>), ApiError> {
    let report = state.discogs_usage.usage().await?;
    Ok((admin.cookie, Json(report.into())))
}
