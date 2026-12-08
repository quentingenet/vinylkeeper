//! The Discogs API as the use cases see it (DiscogsClient of app/services/album_enrichment_service.py).
//! The adapter spaces the requests, backs off on 429 and counts every answer for the admin gauge.

use std::future::Future;
use std::time::Duration;

use serde_json::Value;
use vinylkeeper_domain::discogs_usage::DiscogsSource;

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum DiscogsError {
    /// Transient failure (rate limit exhausted, 5xx, network): retry later
    #[error("{0}")]
    Unavailable(String),
    /// Discogs refuses the resource (401/403, a private collection, prices without seller
    /// settings): retrying is useless
    #[error("{0}")]
    AccessDenied(String),
}

/// An answer of Discogs as it came, whatever its status
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DiscogsAnswer {
    pub status: u16,
    pub body: Vec<u8>,
    /// The message of httpx's raise_for_status, None for a 2xx
    pub refusal: Option<String>,
}

impl DiscogsAnswer {
    /// response.text
    pub fn text(&self) -> String {
        String::from_utf8_lossy(&self.body).into_owned()
    }

    /// response.json()
    pub fn json(&self) -> Result<Value, serde_json::Error> {
        serde_json::from_slice(&self.body)
    }
}

pub trait DiscogsApi: Send + Sync {
    /// GET a resource, its path relative to DISCOGS_API_URL with its query, at the pace of the
    /// client and retried on 429. None on 404.
    fn get(&self, path: &str) -> impl Future<Output = Result<Option<Value>, DiscogsError>> + Send;

    /// A single request, never paced nor retried, its answer left to the caller. Fails only when
    /// no answer came.
    fn fetch(&self, path: &str)
    -> impl Future<Output = Result<DiscogsAnswer, DiscogsError>> + Send;
}

/// How a client of a background task calls Discogs: the source its calls are counted for, its
/// attempts on 429, the time between two requests and the timeout of each
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ClientPace {
    pub source: DiscogsSource,
    pub max_attempts: usize,
    pub min_interval: Duration,
    pub timeout: Duration,
}

/// The Authorization header of a member's OAuth credentials, signed afresh for each request
pub type Authorization = std::sync::Arc<dyn Fn() -> String + Send + Sync>;

/// Makes a client per task, as Python makes a DiscogsClient per run: each keeps its own pace
pub trait DiscogsClients: Send + Sync {
    type Client: DiscogsApi;

    fn client(&self, pace: ClientPace) -> Self::Client;

    /// A client signing as a member instead of with the application token
    fn signed_client(&self, pace: ClientPace, authorization: Authorization) -> Self::Client;
}
