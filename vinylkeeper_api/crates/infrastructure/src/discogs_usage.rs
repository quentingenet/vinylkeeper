//! The table discogs_api_usage, with the queries of app/repositories/discogs_usage_repository.py

use sqlx::{FromRow, PgPool};
use time::OffsetDateTime;
use vinylkeeper_application::discogs_usage::{DiscogsUsageRepository, HourCounts};
use vinylkeeper_application::error::AppError;
use vinylkeeper_domain::discogs_usage::{UsageCounts, UsageRow};

#[derive(FromRow)]
struct UsageRowRecord {
    hour: OffsetDateTime,
    source: String,
    calls: i32,
    rate_limited: i32,
    min_remaining: Option<i32>,
}

#[derive(Clone)]
pub struct PgDiscogsUsageRepository {
    pool: PgPool,
}

impl PgDiscogsUsageRepository {
    pub fn new(pool: PgPool) -> Self {
        Self { pool }
    }
}

impl DiscogsUsageRepository for PgDiscogsUsageRepository {
    async fn add(&self, counts: &HourCounts) -> Result<(), AppError> {
        let mut hours = Vec::with_capacity(counts.len());
        let mut sources = Vec::with_capacity(counts.len());
        let mut calls = Vec::with_capacity(counts.len());
        let mut rate_limited = Vec::with_capacity(counts.len());
        let mut remaining = Vec::with_capacity(counts.len());
        for ((hour, source), count) in counts {
            hours.push(*hour);
            sources.push(source.name());
            calls.push(count.calls);
            rate_limited.push(count.rate_limited);
            remaining.push(count.min_remaining);
        }
        // LEAST leaves a null out: a count without the header keeps the known value
        sqlx::query(concat!(
            "INSERT INTO discogs_api_usage AS u (hour, source, calls, rate_limited, min_remaining) ",
            "SELECT * FROM unnest($1::timestamptz[], $2::text[], $3::int8[], $4::int8[], $5::int8[]) ",
            "ON CONFLICT (hour, source) DO UPDATE SET calls = u.calls + excluded.calls, ",
            "rate_limited = u.rate_limited + excluded.rate_limited, ",
            "min_remaining = least(u.min_remaining, excluded.min_remaining)",
        ))
        .bind(&hours)
        .bind(&sources)
        .bind(&calls)
        .bind(&rate_limited)
        .bind(&remaining)
        .execute(&self.pool)
        .await
        .map_err(AppError::unexpected)?;
        Ok(())
    }

    async fn since(&self, start: OffsetDateTime) -> Result<Vec<UsageRow>, AppError> {
        let rows: Vec<UsageRowRecord> = sqlx::query_as(concat!(
            "SELECT hour, source, calls, rate_limited, min_remaining FROM discogs_api_usage ",
            "WHERE hour >= $1 ORDER BY hour, source",
        ))
        .bind(start)
        .fetch_all(&self.pool)
        .await
        .map_err(AppError::unexpected)?;
        Ok(rows
            .into_iter()
            .map(|row| UsageRow {
                hour: row.hour,
                source: row.source,
                counts: UsageCounts {
                    calls: i64::from(row.calls),
                    rate_limited: i64::from(row.rate_limited),
                    min_remaining: row.min_remaining.map(i64::from),
                },
            })
            .collect())
    }

    async fn delete_before(&self, start: OffsetDateTime) -> Result<u64, AppError> {
        let deleted = sqlx::query("DELETE FROM discogs_api_usage WHERE hour < $1")
            .bind(start)
            .execute(&self.pool)
            .await
            .map_err(AppError::unexpected)?;
        Ok(deleted.rows_affected())
    }
}
