//! The scheduled jobs, run by cron in the API container (app/cli of the Python backend):
//!
//! ```text
//! vinylkeeper-api enrich-albums [--limit N] [--dry-run] [--skip-masters] [--skip-editions]
//!                               [--refresh-titles] [--refresh-editions-before YYYY-MM-DD]
//!                               [--skip-prices]
//! vinylkeeper-api refresh-rates
//! ```
//!
//! enrich-albums fetches the Discogs metadata of the albums not enriched yet and gives them their
//! rule moods, then works through the collection re-evaluations queued from the dashboard and
//! left unfinished. refresh-rates fetches today's EUR exchange rates (ECB, published around
//! 16:00 Paris time on working days).

use std::sync::Arc;

use time::macros::format_description;
use time::{Date, OffsetDateTime};
use vinylkeeper_application::discogs_usage::{DiscogsUsageService, UsageRecorder};
use vinylkeeper_application::enrichment_job::{
    BackfillOptions, BackfillService, DISCOGS_MIN_INTERVAL,
};
use vinylkeeper_application::prices::{PriceService, QueueReport, QueueRun};
use vinylkeeper_infrastructure::discogs::DiscogsHttp;
use vinylkeeper_infrastructure::discogs_usage::PgDiscogsUsageRepository;
use vinylkeeper_infrastructure::enrichment::PgEnrichmentRepository;
use vinylkeeper_infrastructure::exchange_rates::FrankfurterRates;
use vinylkeeper_infrastructure::prices::PgPriceRepository;

use crate::config::Settings;
use crate::usage_writer::UsageWriter;

pub const USAGE: &str = "\
Usage:
  vinylkeeper-api                  serve the API
  vinylkeeper-api enrich-albums    [--limit N] [--dry-run] [--skip-masters] [--skip-editions]
                                   [--refresh-titles] [--refresh-editions-before YYYY-MM-DD]
                                   [--skip-prices]
  vinylkeeper-api refresh-rates
  vinylkeeper-api migrate          apply the schema migrations (DATABASE_URL only)

enrich-albums:
  --limit N         fetch at most N releases (and N masters, N pressings)
  --dry-run         only count what is pending, no Discogs call, no write
  --skip-masters    fetch releases only (original years can be fetched later)
  --skip-editions   do not catch up pressing details of albums enriched before they were stored
  --refresh-titles  also rewrite the title, cover and artists of albums enriched before
                    they followed Discogs, one call each
  --refresh-editions-before YYYY-MM-DD
                    also fetch again the pressing details stored before that day (UTC), one
                    call each; resumable
  --skip-prices     do not finish the re-evaluations queued from the dashboard";

type Failure = Box<dyn std::error::Error>;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Command {
    Serve,
    EnrichAlbums(EnrichArgs),
    RefreshRates,
    Migrate,
    Help,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct EnrichArgs {
    pub backfill: BackfillOptions,
    pub dry_run: bool,
    pub skip_prices: bool,
}

/// The command of the arguments after the program name
pub fn parse(args: &[String]) -> Result<Command, String> {
    let Some((name, rest)) = args.split_first() else {
        return Ok(Command::Serve);
    };
    match name.as_str() {
        "-h" | "--help" | "help" => Ok(Command::Help),
        "refresh-rates" => match rest.first() {
            None => Ok(Command::RefreshRates),
            Some(extra) => Err(format!("refresh-rates takes no argument, got {extra}")),
        },
        "enrich-albums" => parse_enrich(rest).map(Command::EnrichAlbums),
        "migrate" => match rest.first() {
            None => Ok(Command::Migrate),
            Some(extra) => Err(format!("migrate takes no argument, got {extra}")),
        },
        other => Err(format!("unknown command {other}")),
    }
}

fn parse_enrich(args: &[String]) -> Result<EnrichArgs, String> {
    let mut parsed = EnrichArgs::default();
    let mut args = args.iter();
    while let Some(arg) = args.next() {
        let (flag, inline) = match arg.split_once('=') {
            Some((flag, value)) => (flag, Some(value.to_owned())),
            None => (arg.as_str(), None),
        };
        let mut value = |name: &str| {
            inline
                .clone()
                .or_else(|| args.next().cloned())
                .ok_or_else(|| format!("{name} needs a value"))
        };
        match flag {
            "--limit" => {
                let text = value("--limit")?;
                let limit: i64 = text
                    .parse()
                    .ok()
                    .filter(|limit| *limit >= 0)
                    .ok_or_else(|| format!("--limit takes a number, got {text}"))?;
                // 0 is no limit, as `if limit:` in Python
                parsed.backfill.limit = (limit > 0).then_some(limit);
            }
            "--refresh-editions-before" => {
                parsed.backfill.refresh_editions_before =
                    Some(utc_day(&value("--refresh-editions-before")?)?);
            }
            "--dry-run" if inline.is_none() => parsed.dry_run = true,
            "--skip-masters" if inline.is_none() => parsed.backfill.skip_masters = true,
            "--skip-editions" if inline.is_none() => parsed.backfill.skip_editions = true,
            "--refresh-titles" if inline.is_none() => parsed.backfill.refresh_titles = true,
            "--skip-prices" if inline.is_none() => parsed.skip_prices = true,
            _ => return Err(format!("unknown argument {arg}")),
        }
    }
    Ok(parsed)
}

/// Midnight UTC of a YYYY-MM-DD day
fn utc_day(text: &str) -> Result<OffsetDateTime, String> {
    Date::parse(text, format_description!("[year]-[month]-[day]"))
        .map(|day| day.midnight().assume_utc())
        .map_err(|_| format!("expected a YYYY-MM-DD day, got {text}"))
}

pub async fn enrich_albums(settings: &Settings, args: &EnrichArgs) -> Result<(), Failure> {
    let pool = vinylkeeper_infrastructure::db::pool(&settings.db)?;
    let recorder = Arc::new(UsageRecorder::default());
    let discogs = DiscogsHttp::new(settings.discogs.clone(), recorder.clone())?;
    let backfill = BackfillService::new(PgEnrichmentRepository::new(pool.clone()), discogs.clone());
    let prices = PriceService::new(
        PgPriceRepository::new(pool.clone()),
        discogs,
        FrankfurterRates::new(&settings.exchange_rates_url)?,
    );
    let usage = Arc::new(DiscogsUsageService::new(PgDiscogsUsageRepository::new(
        pool.clone(),
    )));

    if args.dry_run {
        let backlog = backfill.backlog(&args.backfill).await?;
        let queued = if args.skip_prices {
            0
        } else {
            prices.queued().await?
        };
        let calls = backlog.calls() as f64 + queued as f64;
        let minutes = calls * DISCOGS_MIN_INTERVAL.as_secs_f64() / 60.0;
        println!(
            "Pending: {} release(s), {} master(s), {} pressing(s), {} title(s), {queued} queued \
             price(s) (~{minutes:.0} min; masters of pending releases are not counted yet)",
            backlog.releases, backlog.masters, backlog.editions, backlog.titles
        );
        pool.close().await;
        return Ok(());
    }

    // The calls of a long run show on the admin gauge while it runs, not only at the end
    let writer = UsageWriter::start(usage.clone(), recorder);
    let outcome = backfill_then_prices(&backfill, &prices, args).await;
    writer.stop().await;
    let outcome = match outcome {
        Ok(report) => usage.purge().await.map(|purged| (report, purged)),
        Err(error) => Err(error),
    };
    pool.close().await;
    let ((report, queue), purged) = outcome?;

    if report.with_moods + report.without_moods > 0 {
        println!(
            "Moods: {} album(s) with moods, {} without",
            report.with_moods, report.without_moods
        );
    }
    if purged > 0 {
        println!("Discogs usage: {purged} hour row(s) older than a month removed");
    }
    let QueueReport {
        done,
        missing,
        refused,
    } = match queue {
        Some(QueueRun::Worked(queue)) => queue,
        Some(QueueRun::Busy) => {
            println!(
                "Prices skipped: a re-evaluation of the dashboard is working through the queue"
            );
            QueueReport::default()
        }
        None => QueueReport::default(),
    };
    println!(
        "Done: {} enriched, {} not found on Discogs, {} master(s) resolved ({} album rows), {} \
         pressing(s) caught up, {} title(s) refreshed, {done} price(s) ({missing} without price), \
         {} skipped (retry by running the command again)",
        report.enriched,
        report.not_found,
        report.masters_done,
        report.master_rows_updated,
        report.editions_done,
        report.titles_refreshed,
        report.failed.len()
    );
    if refused {
        println!(
            "Prices stopped: Discogs refuses them (seller settings of the token account, in EUR)"
        );
    }
    if !report.failed.is_empty() {
        let shown: Vec<&str> = report.failed.iter().take(50).map(String::as_str).collect();
        tracing::warn!("Album enrichment skipped: {}", shown.join(", "));
    }
    Ok(())
}

type Backfill = BackfillService<PgEnrichmentRepository, DiscogsHttp>;
type Prices = PriceService<PgPriceRepository, DiscogsHttp, FrankfurterRates>;
type BackfillReport = vinylkeeper_application::enrichment_job::BackfillReport;

async fn backfill_then_prices(
    backfill: &Backfill,
    prices: &Prices,
    args: &EnrichArgs,
) -> Result<(BackfillReport, Option<QueueRun>), vinylkeeper_application::error::AppError> {
    let report = backfill.run(&args.backfill).await?;
    let queue = if args.skip_prices {
        None
    } else {
        Some(prices.work_queue().await?)
    };
    Ok((report, queue))
}

pub async fn refresh_rates(settings: &Settings) -> Result<(), Failure> {
    let pool = vinylkeeper_infrastructure::db::pool(&settings.db)?;
    // No Discogs call: the counter only completes the client
    let discogs = DiscogsHttp::new(settings.discogs.clone(), Arc::default())?;
    let prices = PriceService::new(
        PgPriceRepository::new(pool.clone()),
        discogs,
        FrankfurterRates::new(&settings.exchange_rates_url)?,
    );
    let outcome = async {
        let refreshed = prices.refresh_rates().await?;
        Ok::<_, vinylkeeper_application::error::AppError>((refreshed, prices.rates().await?))
    }
    .await;
    pool.close().await;
    let (refreshed, rates) = outcome?;
    for (currency, rate) in rates {
        match rate {
            None => println!("{currency}: no rate yet"),
            Some((rate, day)) => {
                println!("{currency}: 1 EUR = {rate} {currency} (ECB rate of {day})");
            }
        }
    }
    println!(
        "{}",
        if refreshed {
            "Done: rates refreshed"
        } else {
            "Done: source unavailable, the previous rates stay"
        }
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(text: &str) -> Vec<String> {
        text.split_whitespace().map(str::to_owned).collect()
    }

    #[test]
    fn no_argument_serves_the_api() {
        assert_eq!(parse(&[]), Ok(Command::Serve));
        assert_eq!(parse(&args("refresh-rates")), Ok(Command::RefreshRates));
        assert_eq!(parse(&args("migrate")), Ok(Command::Migrate));
        assert!(parse(&args("migrate now")).is_err());
        assert_eq!(parse(&args("--help")), Ok(Command::Help));
        assert!(parse(&args("refresh-rates now")).is_err());
        assert!(parse(&args("serve")).is_err());
    }

    #[test]
    fn enrich_albums_reads_the_options_of_python() {
        let Ok(Command::EnrichAlbums(parsed)) = parse(&args(
            "enrich-albums --limit 10 --dry-run --skip-masters --skip-editions --refresh-titles \
             --refresh-editions-before=2026-11-01 --skip-prices",
        )) else {
            panic!("refused");
        };
        assert_eq!(parsed.backfill.limit, Some(10));
        assert!(parsed.dry_run && parsed.skip_prices);
        assert!(parsed.backfill.skip_masters && parsed.backfill.skip_editions);
        assert!(parsed.backfill.refresh_titles);
        assert_eq!(
            parsed
                .backfill
                .refresh_editions_before
                .map(|day| day.unix_timestamp()),
            Some(1_793_491_200)
        );
    }

    #[test]
    fn enrich_albums_refuses_what_it_cannot_read() {
        let enrich = |text: &str| parse(&args(&format!("enrich-albums {text}")));
        assert_eq!(
            enrich("--limit 0"),
            Ok(Command::EnrichAlbums(EnrichArgs::default()))
        );
        assert!(enrich("--limit").is_err());
        assert!(enrich("--limit -1").is_err());
        assert!(enrich("--limit ten").is_err());
        assert!(enrich("--refresh-editions-before 01/11/2026").is_err());
        assert!(enrich("--dry-run=yes").is_err());
        assert!(enrich("--force").is_err());
    }
}
