//! Requests to the Discogs API (DiscogsClient of app/services/album_enrichment_service.py). One
//! HTTP client is shared by the whole process, like app.state.http_client; each use builds a
//! DiscogsClient on it, with its own pace, so that a slow import never delays a search.

use std::sync::Arc;
use std::time::Duration;

use reqwest::header::{AUTHORIZATION, USER_AGENT};
use reqwest::redirect::Policy;
use serde_json::Value;
use tokio::sync::Mutex;
use tokio::time::{Instant, sleep};
use vinylkeeper_application::discogs::{
    Authorization, ClientPace, DiscogsAnswer, DiscogsApi, DiscogsClients, DiscogsError,
};
use vinylkeeper_application::discogs_usage::UsageRecorder;
use vinylkeeper_domain::discogs_usage::{DiscogsSource, remaining_value};

/// The authenticated limit is 60 requests a minute
const MIN_INTERVAL: Duration = Duration::from_millis(1050);
const RATE_LIMIT_HEADER: &str = "X-Discogs-Ratelimit-Remaining";

/// DISCOGS_API_URL, DISCOGS_API_KEY and USER_AGENT, all required as in config_env.py
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DiscogsSettings {
    pub api_url: String,
    pub api_key: String,
    pub user_agent: String,
}

#[derive(Debug, thiserror::Error)]
#[error("cannot build the HTTP client of Discogs: {0}")]
pub struct DiscogsHttpError(#[from] reqwest::Error);

/// The HTTP client, the settings and the usage counter shared by every DiscogsClient
#[derive(Clone)]
pub struct DiscogsHttp {
    client: reqwest::Client,
    settings: Arc<DiscogsSettings>,
    usage: Arc<UsageRecorder>,
}

impl DiscogsHttp {
    /// Opens no connection. The timeouts of the shared httpx client; redirects are not followed,
    /// as httpx does by default.
    pub fn new(
        settings: DiscogsSettings,
        usage: Arc<UsageRecorder>,
    ) -> Result<Self, DiscogsHttpError> {
        let client = reqwest::Client::builder()
            .connect_timeout(Duration::from_secs(10))
            .timeout(Duration::from_secs(30))
            .redirect(Policy::none())
            .build()?;
        Ok(Self {
            client,
            settings: Arc::new(settings),
            usage,
        })
    }

    pub(crate) fn settings(&self) -> &DiscogsSettings {
        &self.settings
    }

    pub(crate) fn reqwest(&self) -> &reqwest::Client {
        &self.client
    }

    /// Counts the answer for the admin gauge. Gives X-Discogs-Ratelimit-Remaining.
    pub(crate) fn record(
        &self,
        source: DiscogsSource,
        response: &reqwest::Response,
    ) -> Option<String> {
        let remaining = response
            .headers()
            .get(RATE_LIMIT_HEADER)
            .and_then(|value| value.to_str().ok())
            .map(str::to_owned);
        self.usage
            .record(source, response.status().as_u16(), remaining.as_deref());
        remaining
    }

    /// A client whose calls are counted for that source, with the defaults of Python: five
    /// attempts and 1.05 s between two requests
    pub fn client(&self, source: DiscogsSource) -> DiscogsClient {
        DiscogsClient {
            http: self.clone(),
            source,
            max_attempts: Pacing::DEFAULT.backoff.len(),
            min_interval: MIN_INTERVAL,
            timeout: None,
            authorization: None,
            pacing: Pacing::DEFAULT,
            last_request_at: Mutex::new(None),
        }
    }
}

impl DiscogsClients for DiscogsHttp {
    type Client = DiscogsClient;

    fn client(&self, pace: ClientPace) -> DiscogsClient {
        self.client(pace.source)
            .max_attempts(pace.max_attempts)
            .min_interval(pace.min_interval)
            .timeout(pace.timeout)
    }

    fn signed_client(&self, pace: ClientPace, authorization: Authorization) -> DiscogsClient {
        DiscogsClients::client(self, pace).authorization(authorization)
    }
}

/// The waits after a 429 and when the remaining quota runs low
#[derive(Debug, Clone, Copy)]
struct Pacing {
    backoff: &'static [Duration],
    low_remaining_threshold: i64,
    low_remaining_pause: Duration,
}

impl Pacing {
    const DEFAULT: Self = Self {
        backoff: &[
            Duration::from_secs(5),
            Duration::from_secs(10),
            Duration::from_secs(20),
            Duration::from_secs(40),
            Duration::from_secs(60),
        ],
        low_remaining_threshold: 2,
        low_remaining_pause: Duration::from_secs(10),
    };
}

pub struct DiscogsClient {
    http: DiscogsHttp,
    source: DiscogsSource,
    max_attempts: usize,
    min_interval: Duration,
    timeout: Option<Duration>,
    authorization: Option<Authorization>,
    pacing: Pacing,
    /// Held during the wait, so that concurrent calls of one client keep the pace too
    last_request_at: Mutex<Option<Instant>>,
}

impl DiscogsClient {
    /// One attempt: a request worker never waits on a backoff
    pub fn max_attempts(mut self, attempts: usize) -> Self {
        self.max_attempts = attempts.max(1);
        self
    }

    pub fn min_interval(mut self, interval: Duration) -> Self {
        self.min_interval = interval;
        self
    }

    /// The timeout of each request, in place of the 30 s of the shared client
    pub fn timeout(mut self, timeout: Duration) -> Self {
        self.timeout = Some(timeout);
        self
    }

    /// Signs as a member instead of with the application token
    pub fn authorization(mut self, authorization: Authorization) -> Self {
        self.authorization = Some(authorization);
        self
    }

    async fn throttle(&self) {
        let mut last = self.last_request_at.lock().await;
        if let Some(at) = *last {
            let wait = self.min_interval.saturating_sub(at.elapsed());
            if !wait.is_zero() {
                sleep(wait).await;
            }
        }
        *last = Some(Instant::now());
    }

    fn authorization_header(&self) -> String {
        match &self.authorization {
            Some(sign) => sign(),
            None => format!("Discogs token={}", self.http.settings.api_key),
        }
    }

    async fn send(&self, url: &str) -> Result<reqwest::Response, reqwest::Error> {
        let mut request = self
            .http
            .client
            .get(url)
            .header(AUTHORIZATION, self.authorization_header())
            .header(USER_AGENT, &self.http.settings.user_agent);
        if let Some(timeout) = self.timeout {
            request = request.timeout(timeout);
        }
        request.send().await
    }
}

impl DiscogsApi for DiscogsClient {
    async fn fetch(&self, path: &str) -> Result<DiscogsAnswer, DiscogsError> {
        // Only the path is resolved: a query may hold ".." (a search for it)
        if path.split('?').next().unwrap_or_default().contains("..") {
            return Err(DiscogsError::AccessDenied(format!(
                "Refused Discogs path {path:?}"
            )));
        }
        let url = format!("{}{path}", self.http.settings.api_url);
        let unavailable = |error: reqwest::Error| DiscogsError::Unavailable(error.to_string());
        let response = self.send(&url).await.map_err(unavailable)?;
        let status = response.status().as_u16();
        self.http.record(self.source, &response);
        let refusal =
            (!response.status().is_success()).then(|| crate::http_status::status_error(&response));
        let body = response.bytes().await.map_err(unavailable)?;
        Ok(DiscogsAnswer {
            status,
            body: body.to_vec(),
            refusal,
        })
    }

    async fn get(&self, path: &str) -> Result<Option<Value>, DiscogsError> {
        // A URL resolves "..": such a path would reach another resource with the same token
        if path.contains("..") {
            return Err(DiscogsError::AccessDenied(format!(
                "Refused Discogs path {path:?}"
            )));
        }
        let url = format!("{}{path}", self.http.settings.api_url);
        for attempt in 0..self.max_attempts {
            self.throttle().await;
            let response = self.send(&url).await.map_err(|error| {
                DiscogsError::Unavailable(format!("Network error on {path}: {error}"))
            })?;
            let status = response.status().as_u16();
            let remaining = self.http.record(self.source, &response);

            match status {
                429 => {
                    if attempt + 1 < self.max_attempts {
                        let backoff = self.pacing.backoff;
                        sleep(backoff[attempt % backoff.len()]).await;
                    }
                    continue;
                }
                404 => {
                    // Prices answer 404 too while the token account has no seller settings
                    let text = response.text().await.unwrap_or_default();
                    if text.contains("seller settings") {
                        return Err(DiscogsError::AccessDenied(format!(
                            "Discogs needs seller settings to answer {path}"
                        )));
                    }
                    return Ok(None);
                }
                401 | 403 => {
                    return Err(DiscogsError::AccessDenied(format!(
                        "Discogs refused access to {path}"
                    )));
                }
                400.. => {
                    return Err(DiscogsError::Unavailable(format!(
                        "Discogs returned {status} on {path}"
                    )));
                }
                _ => {}
            }
            if remaining_value(remaining.as_deref())
                .is_some_and(|value| value <= self.pacing.low_remaining_threshold)
            {
                sleep(self.pacing.low_remaining_pause).await;
            }
            // Python lets the JSONDecodeError through; here it is a failure like any other
            let invalid = |error: &dyn std::fmt::Display| {
                DiscogsError::Unavailable(format!("Invalid answer on {path}: {error}"))
            };
            let body = response.bytes().await.map_err(|error| invalid(&error))?;
            return serde_json::from_slice(&body)
                .map(Some)
                .map_err(|error| invalid(&error));
        }
        Err(DiscogsError::Unavailable(format!(
            "Rate limited on {path} after {} attempts",
            self.max_attempts
        )))
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex as StdMutex;

    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;
    use vinylkeeper_application::discogs_usage::{DiscogsUsageRepository, HourCounts};
    use vinylkeeper_application::error::AppError;
    use vinylkeeper_domain::discogs_usage::{UsageCounts, UsageRow};

    use super::*;

    const INSTANT: Pacing = Pacing {
        backoff: &[Duration::from_millis(1)],
        low_remaining_threshold: 2,
        low_remaining_pause: Duration::from_millis(1),
    };

    /// A server answering each connection with the next answer of the script, then closing it.
    /// Gives the address and the heads of the requests received.
    async fn serve(answers: Vec<&'static str>) -> (String, Arc<StdMutex<Vec<String>>>) {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = format!("http://{}", listener.local_addr().unwrap());
        let heads = Arc::new(StdMutex::new(Vec::new()));
        let seen = heads.clone();
        tokio::spawn(async move {
            for answer in answers {
                let (mut socket, _) = listener.accept().await.unwrap();
                let mut head = Vec::new();
                let mut buffer = [0u8; 1024];
                while !head.ends_with(b"\r\n\r\n") {
                    let read = socket.read(&mut buffer).await.unwrap();
                    if read == 0 {
                        break;
                    }
                    head.extend_from_slice(&buffer[..read]);
                }
                seen.lock()
                    .unwrap()
                    .push(String::from_utf8_lossy(&head).into_owned());
                socket.write_all(answer.as_bytes()).await.unwrap();
                socket.shutdown().await.unwrap();
            }
        });
        (address, heads)
    }

    fn answer(status: &str, headers: &str, body: &'static str) -> String {
        format!(
            "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n{headers}\r\n{body}",
            body.len()
        )
    }

    fn leak(text: String) -> &'static str {
        Box::leak(text.into_boxed_str())
    }

    fn http(address: &str, usage: &Arc<UsageRecorder>) -> DiscogsHttp {
        let settings = DiscogsSettings {
            api_url: address.to_owned(),
            api_key: "secret".to_owned(),
            user_agent: "VinylKeeper/test".to_owned(),
        };
        DiscogsHttp::new(settings, usage.clone()).unwrap()
    }

    fn client(address: &str, usage: &Arc<UsageRecorder>, source: DiscogsSource) -> DiscogsClient {
        let mut client = http(address, usage)
            .client(source)
            .min_interval(Duration::ZERO);
        client.pacing = INSTANT;
        client
    }

    /// Keeps what the recorder writes
    #[derive(Default)]
    struct Written(StdMutex<HourCounts>);

    impl DiscogsUsageRepository for Written {
        async fn add(&self, counts: &HourCounts) -> Result<(), AppError> {
            self.0.lock().unwrap().extend(counts.clone());
            Ok(())
        }

        async fn since(&self, _: time::OffsetDateTime) -> Result<Vec<UsageRow>, AppError> {
            Ok(Vec::new())
        }

        async fn delete_before(&self, _: time::OffsetDateTime) -> Result<u64, AppError> {
            Ok(0)
        }
    }

    async fn counts(usage: &UsageRecorder, source: DiscogsSource) -> UsageCounts {
        let written = Written::default();
        usage.flush(&written).await;
        let counts = written.0.lock().unwrap();
        counts
            .iter()
            .filter(|((_, counted), _)| *counted == source)
            .fold(UsageCounts::default(), |mut total, (_, value)| {
                total.merge(value);
                total
            })
    }

    #[tokio::test]
    async fn a_resource_is_read_with_the_token_and_counted() {
        let ok = leak(answer(
            "200 OK",
            "X-Discogs-Ratelimit-Remaining: 41\r\nContent-Type: application/json\r\n",
            r#"{"id": 1}"#,
        ));
        let (address, heads) = serve(vec![ok]).await;
        let usage = Arc::new(UsageRecorder::default());
        let found = client(&address, &usage, DiscogsSource::Enrichment)
            .get("/releases/1")
            .await
            .unwrap();
        assert_eq!(found, Some(serde_json::json!({"id": 1})));
        let head = heads.lock().unwrap()[0].to_lowercase();
        assert!(head.starts_with("get /releases/1 http/1.1"));
        assert!(head.contains("authorization: discogs token=secret"));
        assert!(head.contains("user-agent: vinylkeeper/test"));
        let counted = counts(&usage, DiscogsSource::Enrichment).await;
        assert_eq!((counted.calls, counted.min_remaining), (1, Some(41)));
    }

    #[tokio::test]
    async fn a_missing_resource_is_none_unless_seller_settings_are_missing() {
        let missing = leak(answer(
            "404 Not Found",
            "",
            r#"{"message": "Release not found."}"#,
        ));
        let seller = leak(answer(
            "404 Not Found",
            "",
            r#"{"message": "You must fill out your seller settings first."}"#,
        ));
        let (address, _) = serve(vec![missing, seller]).await;
        let usage = Arc::new(UsageRecorder::default());
        let client = client(&address, &usage, DiscogsSource::Price);
        assert_eq!(client.get("/releases/2").await, Ok(None));
        assert_eq!(
            client.get("/marketplace/stats/2").await,
            Err(DiscogsError::AccessDenied(
                "Discogs needs seller settings to answer /marketplace/stats/2".to_owned()
            ))
        );
    }

    #[tokio::test]
    async fn refusals_and_failures_are_told_apart() {
        let forbidden = leak(answer("403 Forbidden", "", ""));
        let failing = leak(answer("502 Bad Gateway", "", ""));
        let (address, _) = serve(vec![forbidden, failing]).await;
        let usage = Arc::new(UsageRecorder::default());
        let client = client(&address, &usage, DiscogsSource::Import);
        assert_eq!(
            client.get("/users/x/collection").await,
            Err(DiscogsError::AccessDenied(
                "Discogs refused access to /users/x/collection".to_owned()
            ))
        );
        assert_eq!(
            client.get("/users/x/wants").await,
            Err(DiscogsError::Unavailable(
                "Discogs returned 502 on /users/x/wants".to_owned()
            ))
        );
    }

    #[tokio::test]
    async fn a_rate_limit_is_retried_then_given_up() {
        let limited = leak(answer("429 Too Many Requests", "", ""));
        let ok = leak(answer("200 OK", "", "[]"));
        let (address, _) = serve(vec![limited, limited, ok, limited]).await;
        let usage = Arc::new(UsageRecorder::default());
        let patient = client(&address, &usage, DiscogsSource::Price);
        assert_eq!(patient.get("/x").await, Ok(Some(serde_json::json!([]))));
        let counted = counts(&usage, DiscogsSource::Price).await;
        assert_eq!((counted.calls, counted.rate_limited), (3, 2));
        let hasty = client(&address, &usage, DiscogsSource::Enrichment).max_attempts(1);
        assert_eq!(
            hasty.get("/x").await,
            Err(DiscogsError::Unavailable(
                "Rate limited on /x after 1 attempts".to_owned()
            ))
        );
    }

    #[tokio::test]
    async fn a_path_going_up_is_refused_without_a_request() {
        let usage = Arc::new(UsageRecorder::default());
        let client = client("http://127.0.0.1:9", &usage, DiscogsSource::Import);
        assert_eq!(
            client.get("/users/x/../../oauth/identity").await,
            Err(DiscogsError::AccessDenied(
                "Refused Discogs path \"/users/x/../../oauth/identity\"".to_owned()
            ))
        );
        assert_eq!(counts(&usage, DiscogsSource::Import).await.calls, 0);
    }

    #[tokio::test]
    async fn a_member_signs_instead_of_the_application_and_requests_keep_their_pace() {
        let ok = leak(answer("200 OK", "", "{}"));
        let (address, heads) = serve(vec![ok, ok]).await;
        let usage = Arc::new(UsageRecorder::default());
        let client = client(&address, &usage, DiscogsSource::Import)
            .min_interval(Duration::from_millis(150))
            .authorization(Arc::new(|| "OAuth signed".to_owned()));
        let start = Instant::now();
        client.get("/oauth/identity").await.unwrap();
        client.get("/oauth/identity").await.unwrap();
        assert!(start.elapsed() >= Duration::from_millis(150));
        let heads = heads.lock().unwrap();
        assert!(
            heads[1]
                .to_lowercase()
                .contains("authorization: oauth signed")
        );
    }

    #[tokio::test]
    async fn a_fetch_gives_any_answer_once_with_the_message_of_httpx() {
        let limited = leak(answer("429 Too Many Requests", "", "slow down"));
        let (address, heads) = serve(vec![limited]).await;
        let usage = Arc::new(UsageRecorder::default());
        let client = client(&address, &usage, DiscogsSource::Search);
        let found = client.fetch("/database/search?q=..").await.unwrap();
        assert_eq!((found.status, found.text().as_str()), (429, "slow down"));
        assert!(
            found
                .refusal
                .unwrap()
                .starts_with("Client error '429 Too Many Requests' for url")
        );
        assert_eq!(heads.lock().unwrap().len(), 1);
        assert_eq!(counts(&usage, DiscogsSource::Search).await.rate_limited, 1);
        assert!(matches!(
            client.fetch("/artists/../x").await,
            Err(DiscogsError::AccessDenied(_))
        ));
    }

    #[tokio::test]
    async fn a_network_failure_is_transient_and_not_counted() {
        let usage = Arc::new(UsageRecorder::default());
        let client = client("http://127.0.0.1:9", &usage, DiscogsSource::Search);
        assert!(matches!(
            client.get("/database/search").await,
            Err(DiscogsError::Unavailable(message)) if message.starts_with("Network error on /database/search")
        ));
        assert_eq!(counts(&usage, DiscogsSource::Search).await.calls, 0);
    }
}
