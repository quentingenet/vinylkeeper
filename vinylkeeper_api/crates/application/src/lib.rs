//! Use cases of VinylKeeper. Each service receives what it needs from outside (database, network,
//! clock) through the traits it declares, implemented in the infrastructure crate.

pub mod account;
pub mod atlas;
pub mod auth;
pub mod blocks;
pub mod collection_edits;
pub mod collection_reports;
pub mod collections;
pub mod credentials;
pub mod dashboard;
pub mod discogs;
pub mod discogs_import;
pub mod discogs_oauth;
pub mod discogs_release;
pub mod discogs_usage;
pub mod enrichment;
pub mod enrichment_job;
pub mod error;
pub mod exports;
pub mod external_references;
pub mod images;
pub mod login;
pub mod loose;
pub mod mail;
pub mod member_admin;
pub mod moderation;
pub mod music_search;
pub mod place_reports;
pub mod prices;
pub mod reports;
pub mod session;
pub mod shared;
pub mod signup;
pub mod spinning_now;
pub mod spots;
pub mod wishlist;

/// One line per member action, starting with "Activity:" so that the live logs can be filtered on
/// what happens on the site (log_activity of app/core/logging.py). Usernames only: no email, no
/// password, no token.
#[macro_export]
macro_rules! activity {
    ($who:expr, $($what:tt)+) => {
        tracing::info!("Activity: {} {}", $who, format_args!($($what)+))
    };
}

use std::fmt::Write as _;

use crate::error::AppError;

/// secrets.token_hex(16): 32 lower case hex digits
pub(crate) fn random_hex() -> Result<String, AppError> {
    let mut bytes = [0u8; 16];
    getrandom::fill(&mut bytes).map_err(AppError::unexpected)?;
    Ok(bytes
        .iter()
        .fold(String::with_capacity(32), |mut hex, byte| {
            let _ = write!(hex, "{byte:02x}");
            hex
        }))
}

/// The OFFSET of a page. asyncpg refuses one beyond a bigint: a bare 500 in the Python backend.
pub(crate) fn offset(page: i64, limit: i64) -> Result<i64, AppError> {
    (page - 1)
        .checked_mul(limit)
        .ok_or_else(|| AppError::unexpected(std::io::Error::other("OFFSET out of int64 range")))
}
