//! The PostgreSQL pool, set up like the SQLAlchemy engine of app/db/session.py so that queries
//! behave the same. The session settings matter most. With `timezone` set to Europe/Paris,
//! `now()::date` and the grouping by day give the same results as with the Python backend.

use std::fmt;
use std::str::FromStr;
use std::time::Duration;

use sqlx::postgres::{PgConnectOptions, PgPoolOptions};
use sqlx::{Executor, PgPool};

/// Shown in pg_stat_activity, next to vinylkeeper_back_legacy_old_api for the Python CLIs
const APPLICATION_NAME: &str = "vinylkeeper_api";
/// sqlx sets TimeZone to UTC while connecting, which overrides a startup option. The Python
/// backend uses Europe/Paris, so it is set again on each new connection.
const SET_TIMEZONE: &str = "SET TIME ZONE 'Europe/Paris'";

/// The DB_* settings of the .env, under the same names as for the Python backend
#[derive(Clone, PartialEq, Eq)]
pub struct DbSettings {
    pub url: String,
    /// DB_POOL_SIZE + DB_MAX_OVERFLOW, the most connections SQLAlchemy opens per worker
    pub max_connections: u32,
    /// DB_POOL_TIMEOUT
    pub acquire_timeout: Duration,
    /// DB_POOL_RECYCLE
    pub max_lifetime: Duration,
    /// DB_STATEMENT_TIMEOUT, in milliseconds as PostgreSQL reads it
    pub statement_timeout_ms: u64,
    /// DB_LOCK_TIMEOUT, in milliseconds
    pub lock_timeout_ms: u64,
}

/// The URL holds the database password, so it never goes to the logs
impl fmt::Debug for DbSettings {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("DbSettings")
            .field("url", &"<hidden>")
            .field("max_connections", &self.max_connections)
            .field("acquire_timeout", &self.acquire_timeout)
            .field("max_lifetime", &self.max_lifetime)
            .field("statement_timeout_ms", &self.statement_timeout_ms)
            .field("lock_timeout_ms", &self.lock_timeout_ms)
            .finish()
    }
}

/// Builds the pool without connecting. Like the SQLAlchemy engine, the first connection is opened
/// by the first query, so the API starts even if the database is not ready yet. Only a malformed
/// URL is an error here.
pub fn pool(settings: &DbSettings) -> Result<PgPool, sqlx::Error> {
    let connect = PgConnectOptions::from_str(&settings.url)?
        .application_name(APPLICATION_NAME)
        .options([
            (
                "statement_timeout",
                settings.statement_timeout_ms.to_string(),
            ),
            ("lock_timeout", settings.lock_timeout_ms.to_string()),
        ]);
    let pool = PgPoolOptions::new()
        .max_connections(settings.max_connections)
        .acquire_timeout(settings.acquire_timeout)
        .max_lifetime(settings.max_lifetime)
        // pool_pre_ping=True in Python
        .test_before_acquire(true)
        .after_connect(|connection, _| {
            Box::pin(async move {
                connection.execute(SET_TIMEZONE).await?;
                Ok(())
            })
        })
        .connect_lazy_with(connect);
    Ok(pool)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn debug_hides_the_url() {
        let settings = DbSettings {
            url: "postgresql://user:secret@db/vk".to_owned(),
            max_connections: 12,
            acquire_timeout: Duration::from_secs(7),
            max_lifetime: Duration::from_secs(600),
            statement_timeout_ms: 4000,
            lock_timeout_ms: 1000,
        };
        assert!(!format!("{settings:?}").contains("secret"));
    }
}
