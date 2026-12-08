//! The schema migrations, embedded in the binary from vinylkeeper_api/migrations and run by
//! `vinylkeeper-api migrate`, never at startup.
//!
//! The first migration is the schema Alembic left. A database Alembic migrated to its last
//! revision gets that baseline recorded as applied, without running it; any other Alembic
//! revision is refused, so the two histories never diverge. An empty database runs everything.

use sqlx::migrate::Migrator;
use sqlx::postgres::PgPoolOptions;
use sqlx::{PgPool, Postgres};

pub static MIGRATOR: Migrator = sqlx::migrate!("../../migrations");

/// The last revision of the Alembic history, whose schema the baseline holds
pub const ALEMBIC_HEAD: &str = "d5f1b8e3a2c6";

/// The version of migrations/20261208000000_baseline.sql
pub const BASELINE: i64 = 20_261_208_000_000;

#[derive(Debug, thiserror::Error)]
pub enum MigrationError {
    #[error("database: {0}")]
    Database(#[from] sqlx::Error),
    #[error("migration: {0}")]
    Migrate(#[from] sqlx::migrate::MigrateError),
    #[error(
        "the database is at Alembic revision {0}, not {ALEMBIC_HEAD}: run the Alembic migrations \
         of the last Python release first"
    )]
    AlembicBehind(String),
}

/// What `migrate` did with the Alembic history
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Start {
    /// Already followed by sqlx
    Tracked,
    /// Migrated by Alembic: the baseline was recorded as applied
    FromAlembic,
    /// Empty: the baseline ran
    Empty,
}

/// DATABASE_URL only: the schema is changed before the API starts, with no other setting. One
/// connection, without the statement timeout of the API pool, which the baseline would exceed.
pub async fn run(database_url: &str) -> Result<Start, MigrationError> {
    let pool = PgPoolOptions::new()
        .max_connections(1)
        .connect(database_url)
        .await?;
    let outcome = migrate(&pool).await;
    pool.close().await;
    outcome
}

pub async fn migrate(pool: &PgPool) -> Result<Start, MigrationError> {
    let start = if exists(pool, "public._sqlx_migrations").await? {
        Start::Tracked
    } else if exists(pool, "public.alembic_version").await? {
        let revision: Option<String> =
            sqlx::query_scalar::<Postgres, String>("SELECT version_num FROM alembic_version")
                .fetch_optional(pool)
                .await?;
        match revision {
            Some(revision) if revision == ALEMBIC_HEAD => {
                MIGRATOR.skip(pool, Some(BASELINE)).await?;
                Start::FromAlembic
            }
            other => return Err(MigrationError::AlembicBehind(other.unwrap_or_default())),
        }
    } else {
        Start::Empty
    };
    MIGRATOR.run(pool).await?;
    Ok(start)
}

async fn exists(pool: &PgPool, table: &str) -> Result<bool, sqlx::Error> {
    sqlx::query_scalar("SELECT to_regclass($1) IS NOT NULL")
        .bind(table)
        .fetch_one(pool)
        .await
}
