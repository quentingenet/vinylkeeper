//! Discogs suggested prices of the queued releases, and the daily EUR exchange rates
//! (run_price_requests of app/services/album_price_service.py). The re-evaluate button of the
//! dashboard queues releases, then this run, or the nightly job, works through the queue under one
//! lock for the whole server: a single run spends the Discogs quota.

use std::future::Future;
use std::time::Duration;

use serde_json::Value;
use time::Date;
use time::macros::format_description;
use vinylkeeper_domain::discogs_usage::DiscogsSource;
use vinylkeeper_domain::text::{float_literal, python_strip};

use crate::dashboard::round_cents;
use crate::discogs::{ClientPace, DiscogsApi, DiscogsClients, DiscogsError};
use crate::error::AppError;
use crate::loose::{Shape, get, no_attribute, py_str, truthy};

pub const PRICE_CURRENCY: &str = "EUR";
/// Currencies a member can pick besides EUR
pub const CONVERTED_CURRENCIES: [&str; 1] = ["USD"];
const REQUEST_BATCH_SIZE: i64 = 25;

/// Half of the 60 requests a minute of the token: the other half stays for the live search
const BUTTON_PACE: ClientPace = ClientPace {
    source: DiscogsSource::Price,
    max_attempts: 5,
    min_interval: Duration::from_secs(2),
    timeout: Duration::from_secs(20),
};

/// The nightly job has the whole quota: the search is quiet
const NIGHTLY_PACE: ClientPace = ClientPace {
    min_interval: Duration::from_millis(1050),
    ..BUTTON_PACE
};

/// Discogs condition, then vinyl_states.name: the same scale
const DISCOGS_CONDITIONS: [(&str, &str); 8] = [
    ("Mint (M)", "mint"),
    ("Near Mint (NM or M-)", "near_mint"),
    ("Very Good Plus (VG+)", "very_good_plus"),
    ("Very Good (VG)", "very_good"),
    ("Good Plus (G+)", "good_plus"),
    ("Good (G)", "good"),
    ("Fair (F)", "fair"),
    ("Poor (P)", "poor"),
];

/// The album_prices row of a release
#[derive(Debug, Clone, PartialEq)]
pub struct PriceValues {
    /// "ok", or "none" when Discogs has no price
    pub status: &'static str,
    pub very_good: Option<f64>,
    pub very_good_plus: Option<f64>,
    pub near_mint: Option<f64>,
    /// Every condition, keyed like vinyl_states.name, None without prices
    pub suggestions: Option<Vec<(&'static str, f64)>>,
}

pub trait PriceRepository: Send + Sync {
    /// Held while a run works through the queue
    type Lock: Send;

    /// The price lock of the whole server, None when another run holds it
    fn try_lock(&self) -> impl Future<Output = Result<Option<Self::Lock>, AppError>> + Send;

    fn release(&self, lock: Self::Lock) -> impl Future<Output = ()> + Send;

    /// Queued releases, first asked first served: album id and Discogs release id
    fn next_requests(
        &self,
        limit: i64,
    ) -> impl Future<Output = Result<Vec<(i32, String)>, AppError>> + Send;

    /// Stores the prices of the album and takes it out of the queue, together
    fn save_prices(
        &self,
        album_id: i32,
        prices: &PriceValues,
    ) -> impl Future<Output = Result<(), AppError>> + Send;

    fn save_rate(
        &self,
        currency: &str,
        rate: f64,
        published_on: Date,
    ) -> impl Future<Output = Result<(), AppError>> + Send;

    /// Releases waiting in the queue
    fn queued(&self) -> impl Future<Output = Result<i64, AppError>> + Send;

    /// The stored rate of a currency and the day it was published
    fn rate(
        &self,
        currency: &str,
    ) -> impl Future<Output = Result<Option<(f64, Date)>, AppError>> + Send;
}

/// The ECB reference rates (frankfurter.dev)
pub trait ExchangeRateSource: Send + Sync {
    /// The latest rates of these currencies against the base, as JSON. The error says why none
    /// came, as httpx says it.
    fn latest(
        &self,
        base: &str,
        symbols: &[&str],
    ) -> impl Future<Output = Result<Value, String>> + Send;
}

/// What stops the work on the queue
enum Stop {
    /// Discogs refuses or rate-limits, or the prices are not in EUR: the rest stays queued.
    /// `refused` when waiting will not help: access denied or prices not in EUR.
    Blocked { reason: String, refused: bool },
    /// Anything else fails the run
    Failed(AppError),
}

/// What a run did with the queue
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct QueueReport {
    /// Releases priced
    pub done: usize,
    /// Releases Discogs has no price for
    pub missing: usize,
    /// Discogs refuses the prices: seller settings of the token account, in EUR
    pub refused: bool,
}

/// The queue run of the nightly job
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum QueueRun {
    /// A re-evaluation of the dashboard holds the lock and works through the queue
    Busy,
    Worked(QueueReport),
}

impl From<AppError> for Stop {
    fn from(error: AppError) -> Self {
        Self::Failed(error)
    }
}

pub struct PriceService<R, C, X> {
    repository: R,
    clients: C,
    rates: X,
}

impl<R: PriceRepository, C: DiscogsClients, X: ExchangeRateSource> PriceService<R, C, X> {
    pub fn new(repository: R, clients: C, rates: X) -> Self {
        Self {
            repository,
            clients,
            rates,
        }
    }

    /// The background task of the re-evaluate button. Never fails: a failure is logged.
    pub async fn run_requests(&self) {
        let lock = match self.repository.try_lock().await {
            Ok(Some(lock)) => lock,
            // Another run works through the same queue
            Ok(None) => return,
            Err(error) => {
                tracing::error!("Album price requests run failed: {error}");
                return;
            }
        };
        // A re-evaluation shows today's dollar too: one call, the previous rate stays on failure
        let worked = match self.refresh_rates().await {
            Ok(_) => self.work(BUTTON_PACE).await.map(|_| ()),
            Err(error) => Err(error),
        };
        if let Err(error) = worked {
            tracing::error!("Album price requests run failed: {error}");
        }
        self.repository.release(lock).await;
    }

    /// The nightly job: the re-evaluations left by a stopped or rate-limited run, under the lock
    /// of the button. A run of the button in progress is not doubled, it finishes the queue itself.
    pub async fn work_queue(&self) -> Result<QueueRun, AppError> {
        let Some(lock) = self.repository.try_lock().await? else {
            return Ok(QueueRun::Busy);
        };
        let worked = self.work(NIGHTLY_PACE).await;
        self.repository.release(lock).await;
        worked.map(QueueRun::Worked)
    }

    /// Releases waiting in the queue
    pub async fn queued(&self) -> Result<i64, AppError> {
        self.repository.queued().await
    }

    /// The stored rate of each converted currency, None before the first refresh
    pub async fn rates(&self) -> Result<Vec<(&'static str, Option<(f64, Date)>)>, AppError> {
        let mut rates = Vec::with_capacity(CONVERTED_CURRENCIES.len());
        for currency in CONVERTED_CURRENCIES {
            rates.push((currency, self.repository.rate(currency).await?));
        }
        Ok(rates)
    }

    /// Until the queue is empty. Stops when Discogs refuses or rate-limits: the rest stays
    /// queued for the next run.
    async fn work(&self, pace: ClientPace) -> Result<QueueReport, AppError> {
        let client = self.clients.client(pace);
        let mut report = QueueReport::default();
        loop {
            let batch = self.repository.next_requests(REQUEST_BATCH_SIZE).await?;
            if batch.is_empty() {
                return Ok(report);
            }
            for (album_id, external_album_id) in batch {
                match self
                    .price_release(&client, album_id, &external_album_id)
                    .await
                {
                    Ok(true) => report.done += 1,
                    Ok(false) => report.missing += 1,
                    Err(Stop::Blocked { reason, refused }) => {
                        tracing::warn!("Album price requests stopped: {reason}");
                        report.refused = refused;
                        return Ok(report);
                    }
                    Err(Stop::Failed(error)) => return Err(error),
                }
            }
        }
    }

    /// True when Discogs gave prices, false when it has none
    async fn price_release(
        &self,
        client: &C::Client,
        album_id: i32,
        external_album_id: &str,
    ) -> Result<bool, Stop> {
        let data = client
            .get(&format!(
                "/marketplace/price_suggestions/{external_album_id}"
            ))
            .await
            .map_err(|error| match error {
                DiscogsError::Unavailable(reason) => Stop::Blocked {
                    reason,
                    refused: false,
                },
                DiscogsError::AccessDenied(reason) => Stop::Blocked {
                    reason,
                    refused: true,
                },
            })?;
        let prices = parse_price_suggestions(data.as_ref())?;
        self.repository.save_prices(album_id, &prices).await?;
        Ok(prices.status == "ok")
    }

    /// Today's EUR rates, true when refreshed. The previous ones stay when the source does not
    /// answer.
    pub async fn refresh_rates(&self) -> Result<bool, AppError> {
        let rates = match self
            .rates
            .latest(PRICE_CURRENCY, &CONVERTED_CURRENCIES)
            .await
        {
            Ok(payload) => parse_rates(&payload),
            Err(reason) => Err(reason),
        };
        match rates {
            Err(reason) => {
                tracing::warn!("Exchange rates not refreshed, the previous ones stay: {reason}");
                Ok(false)
            }
            Ok((published_on, rates)) => {
                for (currency, rate) in rates {
                    if rate > 0.0 {
                        self.repository
                            .save_rate(currency, rate, published_on)
                            .await?;
                    }
                }
                Ok(true)
            }
        }
    }
}

/// parse_price_suggestions: the album_prices row of a /marketplace/price_suggestions payload
fn parse_price_suggestions(data: Option<&Value>) -> Result<PriceValues, Stop> {
    let mut suggestions: Vec<(&'static str, f64)> = Vec::new();
    match data.filter(|data| truthy(data)) {
        None => {}
        Some(Value::Object(map)) => {
            for (condition, price) in map {
                let Some(&(_, state)) = DISCOGS_CONDITIONS.iter().find(|(c, _)| c == condition)
                else {
                    continue;
                };
                // isinstance(value, (int, float)), a bool included
                let value = match get(price, "value") {
                    Ok(Some(Value::Number(number))) => number.as_f64(),
                    Ok(Some(Value::Bool(flag))) => Some(f64::from(u8::from(*flag))),
                    _ => None,
                };
                let Some(value) = value else {
                    continue;
                };
                let currency = price.get("currency");
                if currency.and_then(Value::as_str) != Some(PRICE_CURRENCY) {
                    return Err(Stop::Blocked {
                        reason: format!(
                            "Discogs prices are in {}, set the seller currency to EUR",
                            currency.map_or_else(|| "None".to_owned(), py_str)
                        ),
                        refused: true,
                    });
                }
                let rounded = round_cents(value);
                match suggestions.iter_mut().find(|(known, _)| *known == state) {
                    Some(entry) => entry.1 = rounded,
                    None => suggestions.push((state, rounded)),
                }
            }
        }
        Some(other) => {
            return Err(Stop::Failed(AppError::unexpected(no_attribute(
                other, "items",
            ))));
        }
    }
    if suggestions.is_empty() {
        return Ok(PriceValues {
            status: "none",
            very_good: None,
            very_good_plus: None,
            near_mint: None,
            suggestions: None,
        });
    }
    let price = |state: &str| {
        suggestions
            .iter()
            .find(|(known, _)| *known == state)
            .map(|(_, value)| *value)
    };
    Ok(PriceValues {
        status: "ok",
        very_good: price("very_good"),
        very_good_plus: price("very_good_plus"),
        near_mint: price("near_mint"),
        suggestions: Some(suggestions.clone()),
    })
}

/// The day the rates were published, and the rate of each converted currency
type Rates = (Date, Vec<(&'static str, f64)>);

/// The date and the rates of a frankfurter.dev answer, or why they cannot be read
fn parse_rates(payload: &Value) -> Result<Rates, String> {
    let field = |value: &Value, key: &str| -> Result<Value, String> {
        match value {
            Value::Object(map) => map.get(key).cloned().ok_or_else(|| format!("'{key}'")),
            other => Err(format!(
                "'{}' object is not subscriptable",
                crate::loose::type_name(other)
            )),
        }
    };
    let date = match field(payload, "date")? {
        Value::String(text) => iso_date(&text)
            .ok_or_else(|| format!("Invalid isoformat string: {}", py_repr_str(&text)))?,
        other => {
            return Err(format!(
                "fromisoformat: argument must be str, not {}",
                crate::loose::type_name(&other)
            ));
        }
    };
    let rates = field(payload, "rates")?;
    let mut found = Vec::new();
    for currency in CONVERTED_CURRENCIES {
        found.push((currency, python_float(&field(&rates, currency)?)?));
    }
    Ok((date, found))
}

fn py_repr_str(text: &str) -> String {
    vinylkeeper_domain::text::python_repr(text)
}

/// date.fromisoformat for the forms a rate date takes: YYYY-MM-DD or YYYYMMDD
fn iso_date(text: &str) -> Option<Date> {
    Date::parse(text, format_description!("[year]-[month]-[day]"))
        .ok()
        .filter(|_| text.len() == 10)
        .or_else(|| {
            (text.len() == 8 && text.bytes().all(|b| b.is_ascii_digit()))
                .then(|| Date::parse(text, format_description!("[year][month][day]")).ok())
                .flatten()
        })
}

/// float(x) of a JSON value
fn python_float(value: &Value) -> Result<f64, String> {
    match value {
        Value::Number(number) => number
            .as_f64()
            .ok_or_else(|| "number out of range".to_owned()),
        Value::Bool(flag) => Ok(f64::from(u8::from(*flag))),
        Value::String(text) => float_literal(python_strip(text))
            .ok_or_else(|| format!("could not convert string to float: {}", py_repr_str(text))),
        other => Err(Shape(format!(
            "float() argument must be a string or a real number, not '{}'",
            crate::loose::type_name(other)
        ))
        .to_string()),
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn prices_follow_python() {
        let payload = json!({
            "Mint (M)": {"currency": "EUR", "value": 30.456},
            "Very Good (VG)": {"currency": "EUR", "value": 12},
            "Very Good Plus (VG+)": {"currency": "EUR", "value": "15"},
            "Unknown": {"currency": "USD", "value": 1}
        });
        let Ok(prices) = parse_price_suggestions(Some(&payload)) else {
            panic!("prices refused");
        };
        assert_eq!(prices.status, "ok");
        assert_eq!(prices.very_good, Some(12.0));
        assert_eq!(prices.very_good_plus, None);
        assert_eq!(
            prices.suggestions,
            Some(vec![("mint", 30.46), ("very_good", 12.0)])
        );
        let Ok(none) = parse_price_suggestions(None) else {
            panic!("no prices refused");
        };
        assert_eq!((none.status, none.suggestions), ("none", None));
        let dollars = json!({"Mint (M)": {"currency": "USD", "value": 3}});
        assert!(matches!(
            parse_price_suggestions(Some(&dollars)),
            Err(Stop::Blocked { reason, refused: true }) if reason == "Discogs prices are in USD, set the seller currency to EUR"
        ));
    }

    #[test]
    fn rates_are_read_like_python() {
        let payload =
            json!({"amount": 1.0, "base": "EUR", "date": "2026-12-04", "rates": {"USD": 1.0563}});
        let (date, rates) = parse_rates(&payload).unwrap();
        assert_eq!(date.to_string(), "2026-12-04");
        assert_eq!(rates, [("USD", 1.0563)]);
        assert!(parse_rates(&json!({"date": "2026-12-04", "rates": {}})).is_err());
        assert!(parse_rates(&json!({"date": 5, "rates": {"USD": 1}})).is_err());
        assert_eq!(
            parse_rates(&json!({"date": "20261204", "rates": {"USD": " 1.5 "}}))
                .unwrap()
                .1,
            [("USD", 1.5)]
        );
    }

    /// A queue of releases, a lock, and Discogs answers by release id
    struct Queue {
        locked: bool,
        pending: std::sync::Mutex<Vec<(i32, String)>>,
        saved: std::sync::Mutex<Vec<(i32, &'static str)>>,
    }

    impl Queue {
        fn new(locked: bool, releases: &[&str]) -> Self {
            Self {
                locked,
                pending: std::sync::Mutex::new(
                    releases
                        .iter()
                        .enumerate()
                        .map(|(index, release)| (index as i32, (*release).to_owned()))
                        .collect(),
                ),
                saved: std::sync::Mutex::default(),
            }
        }
    }

    impl PriceRepository for &Queue {
        type Lock = ();

        async fn try_lock(&self) -> Result<Option<()>, AppError> {
            Ok((!self.locked).then_some(()))
        }

        async fn release(&self, (): ()) {}

        async fn next_requests(&self, limit: i64) -> Result<Vec<(i32, String)>, AppError> {
            let pending = self.pending.lock().unwrap();
            Ok(pending.iter().take(limit as usize).cloned().collect())
        }

        async fn save_prices(&self, album_id: i32, prices: &PriceValues) -> Result<(), AppError> {
            self.pending
                .lock()
                .unwrap()
                .retain(|(id, _)| *id != album_id);
            self.saved.lock().unwrap().push((album_id, prices.status));
            Ok(())
        }

        async fn save_rate(&self, _: &str, _: f64, _: Date) -> Result<(), AppError> {
            Ok(())
        }

        async fn queued(&self) -> Result<i64, AppError> {
            Ok(self.pending.lock().unwrap().len() as i64)
        }

        async fn rate(&self, _: &str) -> Result<Option<(f64, Date)>, AppError> {
            Ok(None)
        }
    }

    #[derive(Clone)]
    struct Market;

    impl DiscogsApi for Market {
        async fn get(&self, path: &str) -> Result<Option<Value>, DiscogsError> {
            match path.rsplit('/').next() {
                Some("1") => Ok(Some(
                    json!({"Very Good (VG)": {"currency": "EUR", "value": 9}}),
                )),
                Some("2") => Ok(Some(json!({}))),
                Some("3") => Err(DiscogsError::AccessDenied("seller settings".into())),
                _ => Err(DiscogsError::Unavailable("429".into())),
            }
        }

        async fn fetch(&self, _: &str) -> Result<crate::discogs::DiscogsAnswer, DiscogsError> {
            unreachable!("prices never fetch raw answers")
        }
    }

    impl DiscogsClients for Market {
        type Client = Self;

        fn client(&self, _: ClientPace) -> Self {
            Self
        }

        fn signed_client(&self, _: ClientPace, _: crate::discogs::Authorization) -> Self {
            Self
        }
    }

    struct NoRates;

    impl ExchangeRateSource for NoRates {
        async fn latest(&self, _: &str, _: &[&str]) -> Result<Value, String> {
            Err("down".into())
        }
    }

    #[tokio::test]
    async fn the_nightly_queue_counts_and_stops_where_discogs_refuses() {
        let queue = Queue::new(false, &["x", "1", "2", "3", "1"]);
        // The first is answered with a rate limit: the run stops, the rest stays queued
        let service = PriceService::new(&queue, Market, NoRates);
        assert_eq!(
            service.work_queue().await.unwrap(),
            QueueRun::Worked(QueueReport::default())
        );
        assert_eq!(service.queued().await.unwrap(), 5);

        queue.pending.lock().unwrap().remove(0);
        assert_eq!(
            service.work_queue().await.unwrap(),
            QueueRun::Worked(QueueReport {
                done: 1,
                missing: 1,
                refused: true
            })
        );
        assert_eq!(*queue.saved.lock().unwrap(), [(1, "ok"), (2, "none")]);
        assert_eq!(service.queued().await.unwrap(), 2);
        assert!(!service.refresh_rates().await.unwrap());
    }

    #[tokio::test]
    async fn the_nightly_queue_leaves_a_running_re_evaluation_alone() {
        let queue = Queue::new(true, &["1"]);
        let service = PriceService::new(&queue, Market, NoRates);
        assert_eq!(service.work_queue().await.unwrap(), QueueRun::Busy);
        assert!(queue.saved.lock().unwrap().is_empty());
    }
}
