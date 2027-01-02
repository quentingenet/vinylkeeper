//! The queries of app/repositories/dashboard_repository.py. The scope ($2) limits them to some
//! collections of the member, all of them when empty.

use sqlx::{FromRow, PgPool};
use time::{Date, OffsetDateTime};
use vinylkeeper_application::dashboard::{
    Addition, CollectionValue, DashboardRepository, MemberCounts, PressingCounts, SiteCounts,
    StatsCollection, UsdRate,
};
use vinylkeeper_application::error::AppError;
use vinylkeeper_domain::spinning::LabelCount;

use crate::blocks::visible_member;
use crate::works::work_key;

/// Every pressing the member keeps, once however many collections hold it
macro_rules! member_pressings {
    () => {
        concat!(
            "(SELECT DISTINCT ca.album_id FROM collection_album ca ",
            "JOIN collections c ON c.id = ca.collection_id ",
            "WHERE c.owner_id = $1 AND (cardinality($2::int4[]) = 0 OR c.id = ANY($2))) p ",
            "JOIN albums a ON a.id = p.album_id",
        )
    };
}

#[derive(FromRow)]
struct ValueRow {
    records: i64,
    priced: i64,
    low: f64,
    average: f64,
    high: f64,
    unconfirmed: i64,
    estimated_at: Option<OffsetDateTime>,
    pending: i64,
}

/// The most frequent values shown of the countries and the formats
const TOP_PRESSING_VALUES: i64 = 8;

/// An album or an artist with the owner and the change of its collection row
#[derive(FromRow)]
struct AdditionRow {
    id: i32,
    title: Option<String>,
    username: String,
    updated_at: OffsetDateTime,
    image_url: Option<String>,
    external_id: String,
}

impl From<AdditionRow> for Addition {
    fn from(row: AdditionRow) -> Self {
        Self {
            id: row.id,
            title: row.title,
            username: row.username,
            updated_at: row.updated_at,
            image_url: row.image_url,
            external_id: row.external_id,
        }
    }
}

#[derive(Clone)]
pub struct PgDashboardRepository {
    pool: PgPool,
}

impl PgDashboardRepository {
    pub fn new(pool: PgPool) -> Self {
        Self { pool }
    }

    async fn label_counts(
        &self,
        sql: &'static str,
        member_id: i32,
        scope: &[i32],
    ) -> Result<Vec<LabelCount>, AppError> {
        let rows: Vec<(String, i64)> = sqlx::query_as(sql)
            .bind(member_id)
            .bind(scope)
            .bind(TOP_PRESSING_VALUES)
            .fetch_all(&self.pool)
            .await
            .map_err(AppError::unexpected)?;
        Ok(rows
            .into_iter()
            .map(|(label, count)| LabelCount { label, count })
            .collect())
    }
}

impl DashboardRepository for PgDashboardRepository {
    async fn value(&self, member_id: i32, scope: &[i32]) -> Result<CollectionValue, AppError> {
        // The sums go to float8 as Python's float(Decimal) does: both round correctly
        let row: ValueRow = sqlx::query_as(concat!(
            "WITH owned AS (SELECT ca.album_id, max(greatest((SELECT count(cc.id) ",
            "FROM collection_album_copies cc WHERE cc.collection_id = ca.collection_id ",
            "AND cc.album_id = ca.album_id), 1)) AS copies, ",
            "bool_or(ca.pressing_confirmed) AS confirmed ",
            "FROM collection_album ca JOIN collections c ON c.id = ca.collection_id ",
            "WHERE c.owner_id = $1 AND c.saved_from_collection_id IS NULL ",
            "AND (cardinality($2::int4[]) = 0 OR c.id = ANY($2)) GROUP BY ca.album_id) ",
            "SELECT count(*) AS records, count(*) FILTER (WHERE p.status = 'ok') AS priced, ",
            "coalesce(sum(p.price_very_good * o.copies), 0)::float8 AS low, ",
            "coalesce(sum(p.price_very_good_plus * o.copies), 0)::float8 AS average, ",
            "coalesce(sum(p.price_near_mint * o.copies), 0)::float8 AS high, ",
            "count(*) FILTER (WHERE o.confirmed IS false) AS unconfirmed, ",
            "max(p.fetched_at) FILTER (WHERE p.status = 'ok') AS estimated_at, ",
            "count(r.album_id) AS pending FROM owned o ",
            "LEFT JOIN album_prices p ON p.album_id = o.album_id ",
            "LEFT JOIN album_price_requests r ON r.album_id = o.album_id",
        ))
        .bind(member_id)
        .bind(scope)
        .fetch_one(&self.pool)
        .await
        .map_err(AppError::unexpected)?;
        Ok(CollectionValue {
            records: row.records,
            priced: row.priced,
            low: row.low,
            average: row.average,
            high: row.high,
            unconfirmed: row.unconfirmed,
            estimated_at: row.estimated_at,
            pending: row.pending,
        })
    }

    async fn usd_rate(&self) -> Result<Option<UsdRate>, AppError> {
        let row: Option<(f64, Date)> = sqlx::query_as(
            "SELECT rate::float8, rate_date FROM exchange_rates WHERE currency = 'USD'",
        )
        .fetch_optional(&self.pool)
        .await
        .map_err(AppError::unexpected)?;
        Ok(row.map(|(rate, published_on)| UsdRate { rate, published_on }))
    }

    async fn refreshable_albums(
        &self,
        member_id: i32,
        max_age_days: i32,
    ) -> Result<Vec<i32>, AppError> {
        sqlx::query_scalar(concat!(
            "SELECT DISTINCT ca.album_id FROM collection_album ca ",
            "JOIN collections c ON c.id = ca.collection_id JOIN albums a ON a.id = ca.album_id ",
            "JOIN external_sources s ON s.id = a.external_source_id ",
            "LEFT JOIN album_prices p ON p.album_id = ca.album_id ",
            "LEFT JOIN album_price_requests r ON r.album_id = ca.album_id ",
            "WHERE c.owner_id = $1 AND c.saved_from_collection_id IS NULL AND s.name = 'discogs' ",
            "AND r.album_id IS NULL ",
            "AND (p.album_id IS NULL OR p.fetched_at < now() - make_interval(days => $2))",
        ))
        .bind(member_id)
        .bind(max_age_days)
        .fetch_all(&self.pool)
        .await
        .map_err(AppError::unexpected)
    }

    async fn recent_refreshes(
        &self,
        member_id: i32,
        window_days: i32,
    ) -> Result<Vec<OffsetDateTime>, AppError> {
        sqlx::query_scalar(concat!(
            "SELECT created_at FROM value_refreshes WHERE user_id = $1 ",
            "AND created_at > now() - make_interval(days => $2) ORDER BY created_at",
        ))
        .bind(member_id)
        .bind(window_days)
        .fetch_all(&self.pool)
        .await
        .map_err(AppError::unexpected)
    }

    async fn queue_refresh(&self, member_id: i32, album_ids: &[i32]) -> Result<i64, AppError> {
        if album_ids.is_empty() {
            return Ok(0);
        }
        let mut tx = self.pool.begin().await.map_err(AppError::unexpected)?;
        let queued: Vec<i32> = sqlx::query_scalar(concat!(
            "INSERT INTO album_price_requests (album_id) SELECT unnest($1::int4[]) ",
            "ON CONFLICT (album_id) DO NOTHING RETURNING album_id",
        ))
        .bind(album_ids)
        .fetch_all(&mut *tx)
        .await
        .map_err(AppError::unexpected)?;
        if !queued.is_empty() {
            sqlx::query("INSERT INTO value_refreshes (user_id) VALUES ($1)")
                .bind(member_id)
                .execute(&mut *tx)
                .await
                .map_err(AppError::unexpected)?;
        }
        tx.commit().await.map_err(AppError::unexpected)?;
        Ok(queued.len() as i64)
    }

    async fn member_counts(&self, member_id: i32) -> Result<MemberCounts, AppError> {
        let (albums, artists, collections, public_collections): (i64, i64, i64, i64) =
            sqlx::query_as(concat!(
                "SELECT (SELECT count(DISTINCT (ca.collection_id, ",
                work_key!(),
                ")) ",
                "FROM collection_album ca JOIN collections c ON c.id = ca.collection_id ",
                "JOIN albums a ON a.id = ca.album_id ",
                "WHERE c.owner_id = $1 AND c.saved_from_collection_id IS NULL), ",
                "(SELECT count(DISTINCT cr.artist_id) FROM collection_artist cr ",
                "JOIN collections c ON c.id = cr.collection_id WHERE c.owner_id = $1), ",
                "(SELECT count(*) FROM collections WHERE owner_id = $1), ",
                "(SELECT count(*) FROM collections WHERE owner_id = $1 AND is_public)",
            ))
            .bind(member_id)
            .fetch_one(&self.pool)
            .await
            .map_err(AppError::unexpected)?;
        Ok(MemberCounts {
            albums,
            artists,
            collections,
            public_collections,
        })
    }

    async fn site_counts(&self) -> Result<SiteCounts, AppError> {
        let (albums, artists, places, moderated_places, public_collections): (
            i64,
            i64,
            i64,
            i64,
            i64,
        ) = sqlx::query_as(concat!(
            "SELECT (SELECT count(*) FROM collection_album), ",
            "(SELECT count(DISTINCT artist_id) FROM collection_artist), ",
            "(SELECT count(*) FROM places WHERE is_valid), ",
            "(SELECT count(*) FROM places WHERE is_valid AND is_moderated), ",
            "(SELECT count(*) FROM collections c JOIN users u ON u.id = c.owner_id ",
            "WHERE c.is_public AND u.is_active AND (",
            "EXISTS (SELECT 1 FROM collection_album ca WHERE ca.collection_id = c.id) ",
            "OR EXISTS (SELECT 1 FROM collection_artist cr WHERE cr.collection_id = c.id)))",
        ))
        .fetch_one(&self.pool)
        .await
        .map_err(AppError::unexpected)?;
        Ok(SiteCounts {
            albums,
            artists,
            places,
            moderated_places,
            public_collections,
        })
    }

    async fn latest_album(&self, viewer_id: i32) -> Result<Option<Addition>, AppError> {
        let row: Option<AdditionRow> = sqlx::query_as(concat!(
            "SELECT a.id, a.title, u.username, ca.updated_at, a.image_url, ",
            "a.external_album_id AS external_id FROM albums a ",
            "JOIN collection_album ca ON ca.album_id = a.id ",
            "JOIN collections c ON c.id = ca.collection_id JOIN users u ON u.id = c.owner_id ",
            "WHERE ca.updated_at IS NOT NULL AND ",
            visible_member!("$1", "c.owner_id"),
            "ORDER BY ca.updated_at DESC LIMIT 1",
        ))
        .bind(viewer_id)
        .fetch_optional(&self.pool)
        .await
        .map_err(AppError::unexpected)?;
        Ok(row.map(Addition::from))
    }

    async fn latest_artist(&self, viewer_id: i32) -> Result<Option<Addition>, AppError> {
        let row: Option<AdditionRow> = sqlx::query_as(concat!(
            "SELECT ar.id, ar.title, u.username, cr.updated_at, ar.image_url, ",
            "ar.external_artist_id AS external_id FROM artists ar ",
            "JOIN collection_artist cr ON cr.artist_id = ar.id ",
            "JOIN collections c ON c.id = cr.collection_id JOIN users u ON u.id = c.owner_id ",
            "WHERE cr.updated_at IS NOT NULL AND ",
            visible_member!("$1", "c.owner_id"),
            "ORDER BY cr.updated_at DESC LIMIT 1",
        ))
        .bind(viewer_id)
        .fetch_optional(&self.pool)
        .await
        .map_err(AppError::unexpected)?;
        Ok(row.map(Addition::from))
    }

    async fn recent_albums(
        &self,
        viewer_id: i32,
        without_work_of: Option<i32>,
        limit: i64,
    ) -> Result<Vec<Addition>, AppError> {
        let rows: Vec<AdditionRow> = sqlx::query_as(concat!(
            "SELECT a.id, a.title, r.username, r.updated_at, a.image_url, ",
            "a.external_album_id AS external_id FROM albums a JOIN (",
            "SELECT DISTINCT ON (",
            work_key!(),
            ") a.id AS album_id, u.username, ca.updated_at ",
            "FROM albums a JOIN collection_album ca ON ca.album_id = a.id ",
            "JOIN collections c ON c.id = ca.collection_id JOIN users u ON u.id = c.owner_id ",
            "WHERE ca.updated_at IS NOT NULL AND ($1::int4 IS NULL OR ",
            work_key!(),
            " NOT IN (",
            "SELECT coalesce(x.external_master_id, 'release:' || x.id::text) FROM albums x ",
            "WHERE x.id = $1)) AND ",
            visible_member!("$3", "c.owner_id"),
            "ORDER BY ",
            work_key!(),
            ", ca.updated_at DESC) r ON r.album_id = a.id ",
            "ORDER BY r.updated_at DESC LIMIT $2",
        ))
        .bind(without_work_of)
        .bind(limit)
        .bind(viewer_id)
        .fetch_all(&self.pool)
        .await
        .map_err(AppError::unexpected)?;
        Ok(rows.into_iter().map(Addition::from).collect())
    }

    async fn stats_collections(&self, member_id: i32) -> Result<Vec<StatsCollection>, AppError> {
        let rows: Vec<(i32, String, i64)> = sqlx::query_as(concat!(
            "SELECT c.id, c.name, count(ca.album_id) FROM collections c ",
            "JOIN collection_album ca ON ca.collection_id = c.id ",
            "WHERE c.owner_id = $1 AND c.saved_from_collection_id IS NULL ",
            "GROUP BY c.id, c.name ORDER BY c.name",
        ))
        .bind(member_id)
        .fetch_all(&self.pool)
        .await
        .map_err(AppError::unexpected)?;
        Ok(rows
            .into_iter()
            .map(|(id, name, albums)| StatsCollection { id, name, albums })
            .collect())
    }

    async fn pressing_counts(
        &self,
        member_id: i32,
        scope: &[i32],
    ) -> Result<PressingCounts, AppError> {
        let (originals, reissues, total): (i64, i64, i64) = sqlx::query_as(concat!(
            "SELECT count(*) FILTER (WHERE a.original_year IS NOT NULL AND a.release_year IS NOT NULL ",
            "AND a.release_year <= a.original_year), ",
            "count(*) FILTER (WHERE a.original_year IS NOT NULL AND a.release_year IS NOT NULL ",
            "AND a.release_year > a.original_year), count(*) FROM ",
            member_pressings!(),
        ))
        .bind(member_id)
        .bind(scope)
        .fetch_one(&self.pool)
        .await
        .map_err(AppError::unexpected)?;
        Ok(PressingCounts {
            originals,
            reissues,
            total,
        })
    }

    async fn pressing_countries(
        &self,
        member_id: i32,
        scope: &[i32],
    ) -> Result<Vec<LabelCount>, AppError> {
        self.label_counts(
            concat!(
                "SELECT a.country, count(*) FROM ",
                member_pressings!(),
                " WHERE a.country IS NOT NULL GROUP BY a.country ",
                "ORDER BY count(*) DESC, a.country LIMIT $3",
            ),
            member_id,
            scope,
        )
        .await
    }

    async fn pressing_formats(
        &self,
        member_id: i32,
        scope: &[i32],
    ) -> Result<Vec<LabelCount>, AppError> {
        // "Album" and "All Media" tell nothing about a pressing
        self.label_counts(
            concat!(
                "SELECT fmt.value, count(*) FROM ",
                member_pressings!(),
                " JOIN unnest(a.formats) AS fmt(value) ON fmt.value NOT IN ('Album', 'All Media') ",
                "GROUP BY fmt.value ORDER BY count(*) DESC, fmt.value LIMIT $3",
            ),
            member_id,
            scope,
        )
        .await
    }
}
