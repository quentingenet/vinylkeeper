//! The calls made to the Discogs API, for the gauge of the admin page
//! (app/services/discogs_usage_service.py). Each process counts its calls per hour and per
//! source, and adds them to the table about once a minute.

use time::{Duration, OffsetDateTime};

/// The parts of the app that call Discogs, as stored in discogs_api_usage.source
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum DiscogsSource {
    Search,
    Metadata,
    Price,
    Import,
    Enrichment,
    OAuth,
}

impl DiscogsSource {
    pub const ALL: [Self; 6] = [
        Self::Search,
        Self::Metadata,
        Self::Price,
        Self::Import,
        Self::Enrichment,
        Self::OAuth,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Self::Search => "search",
            Self::Metadata => "metadata",
            Self::Price => "price",
            Self::Import => "import",
            Self::Enrichment => "enrichment",
            Self::OAuth => "oauth",
        }
    }
}

/// Discogs allows 60 authenticated requests a minute
pub const HOURLY_CAPACITY: i64 = 60 * 60;

/// How often each process writes its counts: they can be that late
pub const FLUSH_INTERVAL_SECONDS: i64 = 60;

/// The calls of one hour and one source
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct UsageCounts {
    pub calls: i64,
    pub rate_limited: i64,
    /// Lowest X-Discogs-Ratelimit-Remaining seen, none when never sent
    pub min_remaining: Option<i64>,
}

impl UsageCounts {
    /// One answer of Discogs, a 429 included
    pub fn record(&mut self, status: u16, remaining: Option<&str>) {
        self.calls += 1;
        if status == 429 {
            self.rate_limited += 1;
        }
        if let Some(value) = remaining_value(remaining) {
            self.add_remaining(Some(value));
        }
    }

    /// Counts of the same hour and source added
    pub fn merge(&mut self, other: &Self) {
        self.calls += other.calls;
        self.rate_limited += other.rate_limited;
        self.add_remaining(other.min_remaining);
    }

    fn add_remaining(&mut self, value: Option<i64>) {
        self.min_remaining = match (self.min_remaining, value) {
            (Some(known), Some(value)) => Some(known.min(value)),
            (known, value) => known.or(value),
        };
    }
}

/// The X-Discogs-Ratelimit-Remaining header when it holds digits only (str.isdigit()). Header
/// values are visible ASCII, so only ASCII digits can reach here.
pub fn remaining_value(header: Option<&str>) -> Option<i64> {
    header
        .filter(|text| !text.is_empty() && text.chars().all(crate::unicode::is_digit))
        .and_then(|text| text.parse().ok())
}

/// The start of the hour, UTC
pub fn hour_of(moment: OffsetDateTime) -> OffsetDateTime {
    moment.to_offset(time::UtcOffset::UTC).truncate_to_hour()
}

/// A row of the table
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UsageRow {
    pub hour: OffsetDateTime,
    pub source: String,
    pub counts: UsageCounts,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UsageTotals {
    pub calls: i64,
    pub rate_limited: i64,
    pub capacity: i64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SourceUsage {
    pub source: String,
    pub calls_current_hour: i64,
    pub calls_last_24_hours: i64,
    pub rate_limited_last_24_hours: i64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HourUsage {
    pub hour: OffsetDateTime,
    pub calls: i64,
    pub rate_limited: i64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UsageReport {
    pub current_hour: UsageTotals,
    pub last_24_hours: UsageTotals,
    /// Every source, the busiest over 24 hours first
    pub by_source: Vec<SourceUsage>,
    /// The last 24 hours, oldest first, the current one last
    pub hours: Vec<HourUsage>,
    pub lowest_remaining: Option<i64>,
}

impl UsageReport {
    /// The rows of the 24 hours ending with the current one. A row ahead of this clock is left
    /// out.
    pub fn new(current_hour: OffsetDateTime, rows: &[UsageRow]) -> Self {
        let first_hour = current_hour - Duration::hours(23);
        let mut hours: Vec<HourUsage> = (0..24)
            .map(|index| HourUsage {
                hour: first_hour + Duration::hours(index),
                calls: 0,
                rate_limited: 0,
            })
            .collect();
        let mut sources: Vec<SourceUsage> = DiscogsSource::ALL
            .iter()
            .map(|source| SourceUsage {
                source: source.name().to_owned(),
                calls_current_hour: 0,
                calls_last_24_hours: 0,
                rate_limited_last_24_hours: 0,
            })
            .collect();
        let mut lowest: Option<i64> = None;
        for row in rows {
            let row_hour = hour_of(row.hour);
            let Some(hour) = hours.iter_mut().find(|hour| hour.hour == row_hour) else {
                continue;
            };
            hour.calls += row.counts.calls;
            hour.rate_limited += row.counts.rate_limited;
            let index = match sources
                .iter()
                .position(|source| source.source == row.source)
            {
                Some(index) => index,
                None => {
                    sources.push(SourceUsage {
                        source: row.source.clone(),
                        calls_current_hour: 0,
                        calls_last_24_hours: 0,
                        rate_limited_last_24_hours: 0,
                    });
                    sources.len() - 1
                }
            };
            let source = &mut sources[index];
            source.calls_last_24_hours += row.counts.calls;
            source.rate_limited_last_24_hours += row.counts.rate_limited;
            if row_hour == current_hour {
                source.calls_current_hour += row.counts.calls;
            }
            if let Some(remaining) = row.counts.min_remaining {
                lowest = Some(lowest.map_or(remaining, |known| known.min(remaining)));
            }
        }
        sources.sort_by(|a, b| {
            b.calls_last_24_hours
                .cmp(&a.calls_last_24_hours)
                .then_with(|| a.source.cmp(&b.source))
        });
        let now = hours.last().cloned().unwrap_or(HourUsage {
            hour: current_hour,
            calls: 0,
            rate_limited: 0,
        });
        Self {
            current_hour: UsageTotals {
                calls: now.calls,
                rate_limited: now.rate_limited,
                capacity: HOURLY_CAPACITY,
            },
            last_24_hours: UsageTotals {
                calls: hours.iter().map(|hour| hour.calls).sum(),
                rate_limited: hours.iter().map(|hour| hour.rate_limited).sum(),
                capacity: HOURLY_CAPACITY * 24,
            },
            by_source: sources,
            hours,
            lowest_remaining: lowest,
        }
    }
}

#[cfg(test)]
mod tests {

    use super::*;

    fn row(hour: OffsetDateTime, source: &str, calls: i64, remaining: Option<i64>) -> UsageRow {
        UsageRow {
            hour,
            source: source.to_owned(),
            counts: UsageCounts {
                calls,
                rate_limited: 1,
                min_remaining: remaining,
            },
        }
    }

    #[test]
    fn a_report_covers_24_hours_and_every_source() {
        let now = time::macros::datetime!(2026-12-07 15:00:00 UTC);
        let rows = [
            row(now - Duration::hours(30), "search", 100, Some(0)),
            row(now - Duration::hours(23), "search", 5, Some(40)),
            row(now, "import", 7, None),
            row(now, "legacy", 7, Some(12)),
        ];
        let report = UsageReport::new(now, &rows);
        assert_eq!(report.hours.len(), 24);
        assert_eq!(report.hours[0].calls, 5);
        assert_eq!(report.current_hour.calls, 14);
        assert_eq!(report.last_24_hours.calls, 19);
        let order: Vec<&str> = report.by_source.iter().map(|s| s.source.as_str()).collect();
        assert_eq!(order[..3], ["import", "legacy", "search"]);
        assert_eq!(report.by_source.len(), 7);
        assert_eq!(report.lowest_remaining, Some(12));
    }

    #[test]
    fn counts_keep_the_lowest_remaining_and_the_429() {
        let mut counts = UsageCounts::default();
        counts.record(200, Some("57"));
        counts.record(429, Some("x"));
        counts.record(200, None);
        assert_eq!(
            counts,
            UsageCounts {
                calls: 3,
                rate_limited: 1,
                min_remaining: Some(57)
            }
        );
    }
}
