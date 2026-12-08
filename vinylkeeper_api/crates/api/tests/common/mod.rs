//! Shared by the integration tests. Calls the app with production-like settings, without network.
#![allow(clippy::unwrap_used, clippy::expect_used, dead_code)]

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::OnceLock;

use axum::body::Body;
use axum::http::{HeaderMap, Request, StatusCode};
use http_body_util::BodyExt;
use tower::ServiceExt;
use vinylkeeper_api::config::Settings;

pub const ALLOWED_ORIGINS: &str =
    "https://example.org,https://www.example.org,capacitor://localhost,ionic://localhost";

/// An RSA key pair made once per test binary with openssl, under cargo's temporary folder. Test
/// keys are never stored in the repository.
pub fn keys_dir() -> &'static Path {
    static DIR: OnceLock<PathBuf> = OnceLock::new();
    DIR.get_or_init(|| {
        let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR"))
            .join(format!("jwt-keys-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let private = dir.join("private_key.pem");
        let public = dir.join("public_key.pem");
        let status = Command::new("openssl")
            .args([
                "genpkey",
                "-algorithm",
                "RSA",
                "-pkeyopt",
                "rsa_keygen_bits:2048",
                "-out",
            ])
            .arg(&private)
            .status()
            .unwrap();
        assert!(status.success(), "openssl genpkey failed");
        let status = Command::new("openssl")
            .args(["pkey", "-pubout", "-in"])
            .arg(&private)
            .arg("-out")
            .arg(&public)
            .status()
            .unwrap();
        assert!(status.success(), "openssl pkey failed");
        dir
    })
}

/// A token signed with the private key of keys_dir, as the API signs its own
pub fn signed(claims: &serde_json::Value) -> String {
    let pem = std::fs::read(keys_dir().join("private_key.pem")).unwrap();
    let key = jsonwebtoken::EncodingKey::from_rsa_pem(&pem).unwrap();
    jsonwebtoken::encode(
        &jsonwebtoken::Header::new(jsonwebtoken::Algorithm::RS256),
        claims,
        &key,
    )
    .unwrap()
}

/// Seconds since the epoch, one hour from now
pub fn in_one_hour() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs() as i64
        + 3600
}

pub fn settings() -> Settings {
    // The pool connects lazily. These tests only reach answers given before any query.
    settings_on("postgresql://user:password@localhost:1/none")
}

fn settings_on(database_url: &str) -> Settings {
    let keys_dir = keys_dir().to_str().unwrap().to_owned();
    let vars = HashMap::from([
        ("APP_ENV", "test"),
        ("BIND_ADDR", "127.0.0.1:0"),
        ("ALLOWED_ORIGINS", ALLOWED_ORIGINS),
        ("DATABASE_URL", database_url),
        ("DB_POOL_SIZE", "2"),
        ("DB_MAX_OVERFLOW", "3"),
        ("DB_POOL_TIMEOUT", "7"),
        ("DB_POOL_RECYCLE", "600"),
        ("DB_STATEMENT_TIMEOUT", "4000"),
        ("DB_LOCK_TIMEOUT", "1000"),
        ("ALGORITHM", "RS256"),
        ("JWT_KEYS_DIR", keys_dir.as_str()),
        ("ACCESS_TOKEN_EXPIRE_MINUTES", "20"),
        ("REFRESH_TOKEN_EXPIRE_MINUTES", "1440"),
        ("RESET_TOKEN_EXPIRE_MINUTES", "10"),
        ("COOKIE_DOMAIN", "example.org"),
        ("SMTP_SERVER", "127.0.0.1:9"),
        ("SMTP_USERNAME", "x"),
        ("SMTP_PASSWORD", "x"),
        ("SMTP_FROM_ADDRESS", "noreply@example.org"),
        ("FRONTEND_URL", "https://example.org"),
        ("PRICE_MAX_AGE_DAYS", "3"),
        ("PRICE_REFRESH_INTERVAL_DAYS", "5"),
        // Nothing listens there: no test reaches Discogs
        ("DISCOGS_API_URL", "http://127.0.0.1:9"),
        ("DISCOGS_API_KEY", "x"),
        ("USER_AGENT", "VinylKeeper/test"),
        ("EXCHANGE_RATES_URL", "http://127.0.0.1:9/v1/latest"),
        ("IMAGE_CACHE_LIFETIME_SECONDS", "345600"),
        ("EMAIL_ADMIN", "admin@example.org"),
    ]);
    Settings::from_lookup(|name| vars.get(name).map(|value| (*value).to_owned())).unwrap()
}

/// The whole app on the PostgreSQL 17 of TEST_DATABASE_URL (tools/test_db.sh), with its pool for
/// the records a test makes and removes itself
pub struct TestApp {
    router: axum::Router,
    pub pool: sqlx::PgPool,
}

impl TestApp {
    pub fn new() -> Self {
        let url = std::env::var("TEST_DATABASE_URL")
            .expect("TEST_DATABASE_URL must point to the test database, see tools/test_db.sh");
        let settings = settings_on(&url);
        let adapters = vinylkeeper_api::state::Adapters::from_settings(&settings).unwrap();
        let pool = adapters.pool.clone();
        Self {
            router: vinylkeeper_api::app(&settings, adapters),
            pool,
        }
    }

    pub async fn send(
        &self,
        method: &str,
        uri: &str,
        headers: &[(&str, &str)],
        body: Option<serde_json::Value>,
    ) -> Answer {
        let mut request = Request::builder().method(method).uri(uri);
        for (name, value) in headers {
            request = request.header(*name, *value);
        }
        let body = match body {
            Some(json) => {
                request = request.header("content-type", "application/json");
                Body::from(json.to_string())
            }
            None => Body::empty(),
        };
        let response = self
            .router
            .clone()
            .oneshot(request.body(body).unwrap())
            .await
            .unwrap();
        answer(response).await
    }
}

async fn answer(response: axum::response::Response) -> Answer {
    let status = response.status();
    let headers = response.headers().clone();
    let body = response
        .into_body()
        .collect()
        .await
        .unwrap()
        .to_bytes()
        .to_vec();
    Answer {
        status,
        headers,
        body,
    }
}

pub struct Answer {
    pub status: StatusCode,
    pub headers: HeaderMap,
    pub body: Vec<u8>,
}

pub async fn call(method: &str, uri: &str, headers: &[(&str, &str)]) -> Answer {
    let mut request = Request::builder().method(method).uri(uri);
    for (name, value) in headers {
        request = request.header(*name, *value);
    }
    let request = request.body(Body::empty()).unwrap();
    let settings = settings();
    let adapters = vinylkeeper_api::state::Adapters::from_settings(&settings).unwrap();
    let response = vinylkeeper_api::app(&settings, adapters)
        .oneshot(request)
        .await
        .unwrap();
    answer(response).await
}

impl Answer {
    pub fn json(&self) -> serde_json::Value {
        serde_json::from_slice(&self.body).unwrap()
    }
}
