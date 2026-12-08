//! The ECB reference rates of frankfurter.dev, free and without key (refresh_exchange_rates of
//! app/services/album_price_service.py)

use std::time::Duration;

use reqwest::redirect::Policy;
use serde_json::Value;
use vinylkeeper_application::prices::ExchangeRateSource;
use vinylkeeper_domain::text::quote_plus;

/// The address Python has in its code, used when EXCHANGE_RATES_URL is not set
pub const DEFAULT_EXCHANGE_RATES_URL: &str = "https://api.frankfurter.dev/v1/latest";

#[derive(Debug, thiserror::Error)]
#[error("cannot build the HTTP client of the exchange rates: {0}")]
pub struct ExchangeRatesError(#[from] reqwest::Error);

#[derive(Clone)]
pub struct FrankfurterRates {
    client: reqwest::Client,
    url: String,
}

impl FrankfurterRates {
    /// The timeouts of the Python run; redirects are not followed, as httpx does by default
    pub fn new(url: &str) -> Result<Self, ExchangeRatesError> {
        let client = reqwest::Client::builder()
            .connect_timeout(Duration::from_secs(10))
            .timeout(Duration::from_secs(20))
            .redirect(Policy::none())
            .build()?;
        Ok(Self {
            client,
            url: url.to_owned(),
        })
    }
}

impl ExchangeRateSource for FrankfurterRates {
    async fn latest(&self, base: &str, symbols: &[&str]) -> Result<Value, String> {
        let url = format!(
            "{}?base={}&symbols={}",
            self.url,
            quote_plus(base),
            quote_plus(&symbols.join(","))
        );
        let response = self
            .client
            .get(url)
            .send()
            .await
            .map_err(|error| error.to_string())?;
        if !response.status().is_success() {
            return Err(crate::http_status::status_error(&response));
        }
        let body = response.bytes().await.map_err(|error| error.to_string())?;
        serde_json::from_slice(&body).map_err(|error| error.to_string())
    }
}
