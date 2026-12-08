//! The price queue, the prices and the exchange rates, with the queries of
//! app/repositories/album_price_repository.py, and the price lock of price_lock().

use sqlx::PgPool;
use time::Date;
use vinylkeeper_application::error::AppError;
use vinylkeeper_application::prices::{PriceRepository, PriceValues};

use crate::advisory_lock::AdvisoryLock;

/// The key of the nightly job too: one run at a time on the whole server
const PRICE_LOCK_KEY: i64 = 7_420_291_002;

#[derive(Clone)]
pub struct PgPriceRepository {
    pool: PgPool,
}

impl PgPriceRepository {
    pub fn new(pool: PgPool) -> Self {
        Self { pool }
    }
}

impl PriceRepository for PgPriceRepository {
    type Lock = AdvisoryLock;

    async fn try_lock(&self) -> Result<Option<AdvisoryLock>, AppError> {
        AdvisoryLock::try_take(&self.pool, PRICE_LOCK_KEY).await
    }

    async fn release(&self, lock: AdvisoryLock) {
        lock.release().await;
    }

    async fn next_requests(&self, limit: i64) -> Result<Vec<(i32, String)>, AppError> {
        let rows: Vec<(i32, Option<String>)> = sqlx::query_as(concat!(
            "SELECT r.album_id, a.external_album_id FROM album_price_requests r ",
            "JOIN albums a ON a.id = r.album_id ORDER BY r.requested_at, r.album_id LIMIT $1",
        ))
        .bind(limit)
        .fetch_all(&self.pool)
        .await
        .map_err(AppError::unexpected)?;
        // str(None) in the path of Python, which Discogs answers with a 404
        Ok(rows
            .into_iter()
            .map(|(id, external)| (id, external.unwrap_or_else(|| "None".to_owned())))
            .collect())
    }

    async fn save_prices(&self, album_id: i32, prices: &PriceValues) -> Result<(), AppError> {
        let suggestions = match &prices.suggestions {
            Some(values) => {
                let map: serde_json::Map<String, serde_json::Value> = values
                    .iter()
                    .map(|(state, value)| ((*state).to_owned(), serde_json::Value::from(*value)))
                    .collect();
                Some(serde_json::Value::Object(map).to_string())
            }
            None => None,
        };
        let mut tx = self.pool.begin().await.map_err(AppError::unexpected)?;
        sqlx::query(concat!(
            "INSERT INTO album_prices (album_id, status, price_very_good, price_very_good_plus, ",
            "price_near_mint, suggestions, fetched_at) ",
            "VALUES ($1, $2, $3, $4, $5, $6::jsonb, now()) ",
            "ON CONFLICT (album_id) DO UPDATE SET status = excluded.status, ",
            "price_very_good = excluded.price_very_good, ",
            "price_very_good_plus = excluded.price_very_good_plus, ",
            "price_near_mint = excluded.price_near_mint, suggestions = excluded.suggestions, ",
            "fetched_at = now()",
        ))
        .bind(album_id)
        .bind(prices.status)
        .bind(prices.very_good)
        .bind(prices.very_good_plus)
        .bind(prices.near_mint)
        .bind(suggestions)
        .execute(&mut *tx)
        .await
        .map_err(AppError::unexpected)?;
        sqlx::query("DELETE FROM album_price_requests WHERE album_id = $1")
            .bind(album_id)
            .execute(&mut *tx)
            .await
            .map_err(AppError::unexpected)?;
        tx.commit().await.map_err(AppError::unexpected)
    }

    async fn save_rate(
        &self,
        currency: &str,
        rate: f64,
        published_on: Date,
    ) -> Result<(), AppError> {
        sqlx::query(concat!(
            "INSERT INTO exchange_rates (currency, rate, rate_date) VALUES ($1, $2, $3) ",
            "ON CONFLICT (currency) DO UPDATE SET rate = excluded.rate, ",
            "rate_date = excluded.rate_date, updated_at = now()",
        ))
        .bind(currency)
        .bind(rate)
        .bind(published_on)
        .execute(&self.pool)
        .await
        .map_err(AppError::unexpected)?;
        Ok(())
    }

    async fn queued(&self) -> Result<i64, AppError> {
        sqlx::query_scalar("SELECT count(*) FROM album_price_requests")
            .fetch_one(&self.pool)
            .await
            .map_err(AppError::unexpected)
    }

    async fn rate(&self, currency: &str) -> Result<Option<(f64, Date)>, AppError> {
        sqlx::query_as("SELECT rate::float8, rate_date FROM exchange_rates WHERE currency = $1")
            .bind(currency)
            .fetch_optional(&self.pool)
            .await
            .map_err(AppError::unexpected)
    }
}
