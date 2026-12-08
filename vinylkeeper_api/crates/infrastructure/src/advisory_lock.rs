//! Session-level advisory locks: one run of a task at a time on the whole server (the price
//! queue, the Discogs imports), as pg_try_advisory_lock in the Python backend.

use sqlx::pool::PoolConnection;
use sqlx::{PgPool, Postgres};
use vinylkeeper_application::error::AppError;

/// A lock held by its own connection. A lock never released (a task cancelled) closes that
/// connection instead of giving it back: the server then drops the lock.
pub struct AdvisoryLock {
    key: i64,
    connection: Option<PoolConnection<Postgres>>,
}

impl AdvisoryLock {
    /// None when another session holds the lock
    pub(crate) async fn try_take(pool: &PgPool, key: i64) -> Result<Option<Self>, AppError> {
        let mut connection = pool.acquire().await.map_err(AppError::unexpected)?;
        let taken: bool = sqlx::query_scalar("SELECT pg_try_advisory_lock($1)")
            .bind(key)
            .fetch_one(&mut *connection)
            .await
            .map_err(AppError::unexpected)?;
        Ok(taken.then(|| Self {
            key,
            connection: Some(connection),
        }))
    }

    pub(crate) async fn release(mut self) {
        let Some(mut connection) = self.connection.take() else {
            return;
        };
        let unlocked = sqlx::query("SELECT pg_advisory_unlock($1)")
            .bind(self.key)
            .execute(&mut *connection)
            .await;
        if let Err(error) = unlocked {
            tracing::error!(
                "Advisory lock {} not released, its connection is closed: {error}",
                self.key
            );
            drop(connection.detach());
        }
    }
}

impl Drop for AdvisoryLock {
    fn drop(&mut self) {
        if let Some(connection) = self.connection.take() {
            drop(connection.detach());
        }
    }
}
