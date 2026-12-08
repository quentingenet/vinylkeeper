//! The gauge of the calls to Discogs (DiscogsUsageService and DiscogsUsageRecorder). The
//! recorder counts the calls of this process in memory; a task adds them to the table about once
//! a minute, then once more at shutdown, so counting costs a few writes a minute whatever the
//! traffic and a crash loses at most a minute.

use std::collections::HashMap;
use std::future::Future;
use std::sync::Mutex;

use time::{Duration, OffsetDateTime};
use vinylkeeper_domain::discogs_usage::{
    DiscogsSource, UsageCounts, UsageReport, UsageRow, hour_of,
};

use crate::error::AppError;

/// How long the hours of the gauge are kept
const RETENTION: Duration = Duration::days(30);

/// Counts of one hour and one source
pub type HourCounts = HashMap<(OffsetDateTime, DiscogsSource), UsageCounts>;

pub trait DiscogsUsageRepository: Send + Sync {
    /// Adds the counts to the rows of their hours, in a single statement
    fn add(&self, counts: &HourCounts) -> impl Future<Output = Result<(), AppError>> + Send;

    /// The rows from that hour on, oldest first
    fn since(
        &self,
        start: OffsetDateTime,
    ) -> impl Future<Output = Result<Vec<UsageRow>, AppError>> + Send;

    /// Removes the rows of the hours before start, gives how many
    fn delete_before(
        &self,
        start: OffsetDateTime,
    ) -> impl Future<Output = Result<u64, AppError>> + Send;
}

/// The counts of this process not written yet. Shared by every Discogs client.
#[derive(Debug, Default)]
pub struct UsageRecorder {
    counts: Mutex<HourCounts>,
}

impl UsageRecorder {
    /// One answer of Discogs, a 429 included; a network failure has none and is not counted.
    /// Never fails: counting must not break the request it counts.
    pub fn record(&self, source: DiscogsSource, status: u16, remaining: Option<&str>) {
        if let Ok(mut counts) = self.counts.lock() {
            counts
                .entry((hour_of(OffsetDateTime::now_utc()), source))
                .or_default()
                .record(status, remaining);
        }
    }

    /// Writes the counts. On failure they stay for the next write, the warning of Python logged.
    pub async fn flush(&self, repository: &impl DiscogsUsageRepository) {
        let counts = match self.counts.lock() {
            Ok(mut counts) => std::mem::take(&mut *counts),
            Err(_) => return,
        };
        if counts.is_empty() {
            return;
        }
        if let Err(error) = repository.add(&counts).await {
            tracing::warn!("Discogs usage not written, kept for the next write: {error}");
            self.give_back(counts);
        }
    }

    fn give_back(&self, unsaved: HourCounts) {
        if let Ok(mut counts) = self.counts.lock() {
            for (key, value) in unsaved {
                counts.entry(key).or_default().merge(&value);
            }
        }
    }
}

pub struct DiscogsUsageService<R> {
    repository: R,
}

impl<R: DiscogsUsageRepository> DiscogsUsageService<R> {
    pub fn new(repository: R) -> Self {
        Self { repository }
    }

    /// The current hour and the 23 before it
    pub async fn usage(&self) -> Result<UsageReport, AppError> {
        let current_hour = hour_of(OffsetDateTime::now_utc());
        let rows = self
            .repository
            .since(current_hour - Duration::hours(23))
            .await?;
        Ok(UsageReport::new(current_hour, &rows))
    }

    pub async fn flush(&self, recorder: &UsageRecorder) {
        recorder.flush(&self.repository).await;
    }

    /// The counts of the gauge are kept a month: removes the older hours, gives how many
    pub async fn purge(&self) -> Result<u64, AppError> {
        let start = hour_of(OffsetDateTime::now_utc()) - RETENTION;
        self.repository.delete_before(start).await
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Failing;

    impl DiscogsUsageRepository for Failing {
        async fn add(&self, _: &HourCounts) -> Result<(), AppError> {
            Err(AppError::unexpected(std::io::Error::other("down")))
        }

        async fn since(&self, _: OffsetDateTime) -> Result<Vec<UsageRow>, AppError> {
            Ok(Vec::new())
        }

        async fn delete_before(&self, _: OffsetDateTime) -> Result<u64, AppError> {
            Ok(0)
        }
    }

    #[tokio::test]
    async fn counts_not_written_stay_for_the_next_write() {
        let recorder = UsageRecorder::default();
        recorder.record(DiscogsSource::Search, 200, Some("40"));
        recorder.flush(&Failing).await;
        recorder.record(DiscogsSource::Search, 429, None);
        let counts = recorder.counts.lock().unwrap();
        let only = counts.values().next().unwrap();
        assert_eq!(
            (only.calls, only.rate_limited, only.min_remaining),
            (2, 1, Some(40))
        );
    }
}
