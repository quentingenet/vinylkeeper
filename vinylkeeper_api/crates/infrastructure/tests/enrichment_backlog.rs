#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The queries of the nightly enrichment job on the PostgreSQL 17 of TEST_DATABASE_URL
//! (tools/test_db.sh). Other tests add albums meanwhile: the lists are checked for the albums of
//! this test only.

use std::time::Duration;

use sqlx::PgPool;
use time::OffsetDateTime;
use vinylkeeper_application::discogs_release::Edition;
use vinylkeeper_application::discogs_usage::{DiscogsUsageRepository, HourCounts};
use vinylkeeper_application::enrichment::EnrichmentRepository;
use vinylkeeper_application::enrichment_job::{EditionUpdate, EnrichmentBacklog, Identity};
use vinylkeeper_application::prices::PriceRepository;
use vinylkeeper_domain::discogs_usage::{DiscogsSource, UsageCounts};
use vinylkeeper_infrastructure::db::{DbSettings, pool};
use vinylkeeper_infrastructure::discogs_usage::PgDiscogsUsageRepository;
use vinylkeeper_infrastructure::enrichment::PgEnrichmentRepository;
use vinylkeeper_infrastructure::prices::PgPriceRepository;

/// The master of a_master_closes_every_pressing_once, far from the ids of the other tests
const MASTER: &str = "993000099";

/// Each test has its own Discogs ids, starting with its prefix: they run at the same time
async fn database(prefix: &str) -> PgPool {
    let url = std::env::var("TEST_DATABASE_URL")
        .expect("TEST_DATABASE_URL must point to the test database, see tools/test_db.sh");
    let pool = pool(&DbSettings {
        url,
        max_connections: 4,
        acquire_timeout: Duration::from_secs(7),
        max_lifetime: Duration::from_secs(600),
        statement_timeout_ms: 4000,
        lock_timeout_ms: 1000,
    })
    .unwrap();
    sqlx::query(
        "INSERT INTO external_sources (name) SELECT 'discogs' \
         WHERE NOT EXISTS (SELECT 1 FROM external_sources WHERE name = 'discogs')",
    )
    .execute(&pool)
    .await
    .unwrap();
    sqlx::query("DELETE FROM albums WHERE external_album_id LIKE $1")
        .bind(format!("{prefix}%"))
        .execute(&pool)
        .await
        .unwrap();
    pool
}

/// An album of this test, with the columns of its enrichment step
async fn album(pool: &PgPool, external: &str, columns: &str) -> i32 {
    let id: i32 = sqlx::query_scalar(
        "INSERT INTO albums (external_album_id, title, external_source_id) \
         SELECT $1, 'Typed title', id FROM external_sources WHERE name = 'discogs' RETURNING id",
    )
    .bind(external)
    .fetch_one(pool)
    .await
    .unwrap();
    if !columns.is_empty() {
        // Test values only, written in this file
        let sql = format!("UPDATE albums SET {columns} WHERE id = $1");
        sqlx::query(sqlx::AssertSqlSafe(sql))
            .bind(id)
            .execute(pool)
            .await
            .unwrap();
    }
    id
}

fn ids(albums: &[(i32, String)]) -> Vec<i32> {
    albums.iter().map(|(id, _)| *id).collect()
}

#[tokio::test]
async fn each_step_lists_its_own_albums() {
    let pool = database("99300001").await;
    let repository = PgEnrichmentRepository::new(pool.clone());
    let never = album(&pool, "9930000101", "").await;
    let without_formats = album(
        &pool,
        "9930000102",
        "enriched_at = now(), enrichment_status = 'ok'",
    )
    .await;
    let gone = album(
        &pool,
        "9930000103",
        "enriched_at = now(), enrichment_status = 'not_found'",
    )
    .await;
    let old_formats = album(
        &pool,
        "9930000104",
        "enriched_at = now(), enrichment_status = 'ok', formats = '{Vinyl}', \
         updated_at = '2026-01-01', artist_name = 'Hirt', title = 'Hirt* - Honey'",
    )
    .await;
    let followed = album(
        &pool,
        "9930000105",
        "enriched_at = now(), enrichment_status = 'ok', formats = '{}', \
         artist_name = 'Al Hirt', title = 'Al Hirt - Honey'",
    )
    .await;

    let releases = ids(&repository.pending_releases(None).await.unwrap());
    assert!(releases.contains(&never));
    assert!(!releases.contains(&without_formats));

    let editions = ids(&repository.pending_editions(None).await.unwrap());
    assert!(editions.contains(&without_formats));
    assert!(!editions.contains(&gone) && !editions.contains(&never));

    let cutoff = OffsetDateTime::now_utc() - time::Duration::days(1);
    let stale = ids(&repository.stale_editions(cutoff, None).await.unwrap());
    assert!(stale.contains(&old_formats));
    assert!(!stale.contains(&followed) && !stale.contains(&without_formats));

    let titles = ids(&repository.stale_titles(None).await.unwrap());
    assert!(titles.contains(&old_formats));
    assert!(!titles.contains(&followed) && !titles.contains(&gone));

    // LIMIT 1 gives one album
    assert_eq!(repository.pending_releases(Some(1)).await.unwrap().len(), 1);
}

#[tokio::test]
async fn pressing_details_and_identity_are_written_alone() {
    let pool = database("99300002").await;
    let repository = PgEnrichmentRepository::new(pool.clone());
    let fetched = album(
        &pool,
        "9930000211",
        "enriched_at = now(), genres = '{Jazz}'",
    )
    .await;
    let closed = album(&pool, "9930000212", "enriched_at = now()").await;
    let touched = album(
        &pool,
        "9930000213",
        "formats = '{Vinyl}', updated_at = '2026-01-01'",
    )
    .await;

    let edition = Edition {
        country: Some("France".into()),
        label: Some("Barclay".into()),
        catno: None,
        formats: vec!["2 × Vinyl".into(), "180 Gram".into()],
    };
    repository
        .save_edition(fetched, &EditionUpdate::Fetched(edition))
        .await
        .unwrap();
    repository
        .save_edition(closed, &EditionUpdate::Closed)
        .await
        .unwrap();
    repository
        .save_edition(touched, &EditionUpdate::Touched)
        .await
        .unwrap();
    repository
        .save_identity(
            fetched,
            &Identity {
                title: Some("Al Hirt - Honey".into()),
                image_url: None,
                artist_name: Some("Al Hirt".into()),
            },
        )
        .await
        .unwrap();

    let (title, country, formats, genres): (String, Option<String>, Vec<String>, Vec<String>) =
        sqlx::query_as("SELECT title, country, formats, genres FROM albums WHERE id = $1")
            .bind(fetched)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(title, "Al Hirt - Honey");
    assert_eq!(country.as_deref(), Some("France"));
    assert_eq!(formats, ["2 × Vinyl", "180 Gram"]);
    assert_eq!(genres, ["Jazz"]);

    let closed_formats: Vec<String> =
        sqlx::query_scalar("SELECT formats FROM albums WHERE id = $1")
            .bind(closed)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert!(closed_formats.is_empty());

    let (formats, recent): (Vec<String>, bool) = sqlx::query_as(
        "SELECT formats, updated_at > now() - interval '1 minute' FROM albums WHERE id = $1",
    )
    .bind(touched)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(formats, ["Vinyl"]);
    assert!(recent);
}

#[tokio::test]
async fn a_master_closes_every_pressing_once() {
    let pool = database("99300003").await;
    let repository = PgEnrichmentRepository::new(pool.clone());
    let columns = format!(
        "enriched_at = now(), enrichment_status = 'pending_master', external_master_id = '{MASTER}'"
    );
    album(&pool, "9930000321", &columns).await;
    album(&pool, "9930000322", &columns).await;

    let masters = repository.pending_masters(None).await.unwrap();
    assert_eq!(masters.iter().filter(|master| *master == MASTER).count(), 1);
    assert_eq!(
        repository
            .save_master_year(MASTER, Some(1972))
            .await
            .unwrap(),
        2
    );
    assert_eq!(repository.save_master_year(MASTER, None).await.unwrap(), 0);
    assert!(
        !repository
            .pending_masters(None)
            .await
            .unwrap()
            .contains(&MASTER.to_owned())
    );
}

#[tokio::test]
async fn the_gauge_keeps_a_month_and_rates_are_read_back() {
    let pool = database("99300004").await;
    let usage = PgDiscogsUsageRepository::new(pool.clone());
    // A source of this test only would not exist: an hour long gone is unique enough
    let long_ago = time::macros::datetime!(2000-01-01 03:00 UTC);
    let mut counts = HourCounts::new();
    counts.insert(
        (long_ago, DiscogsSource::Enrichment),
        UsageCounts {
            calls: 1,
            rate_limited: 0,
            min_remaining: None,
        },
    );
    usage.add(&counts).await.unwrap();
    assert!(
        usage
            .delete_before(long_ago + time::Duration::hours(1))
            .await
            .unwrap()
            >= 1
    );
    assert!(
        usage
            .since(long_ago)
            .await
            .unwrap()
            .iter()
            .all(|row| row.hour != long_ago)
    );

    let prices = PgPriceRepository::new(pool.clone());
    assert!(prices.queued().await.unwrap() >= 0);
    let day = time::macros::date!(2026 - 12 - 04);
    prices.save_rate("USD", 1.0563, day).await.unwrap();
    assert_eq!(prices.rate("USD").await.unwrap(), Some((1.0563, day)));
}
