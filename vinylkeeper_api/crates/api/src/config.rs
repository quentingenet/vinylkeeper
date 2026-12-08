//! Settings read from the environment, with the names of app/core/config_env.py. Docker Compose
//! passes the `.env` file as environment variables, so no file is read here. A setting is added
//! with the feature that uses it.

use std::net::SocketAddr;
use std::path::PathBuf;
use std::str::FromStr;
use std::time::Duration;

use thiserror::Error;
use vinylkeeper_application::dashboard::PricePolicy;
use vinylkeeper_application::discogs_oauth::OAuthSettings;
use vinylkeeper_infrastructure::db::DbSettings;
use vinylkeeper_infrastructure::discogs::DiscogsSettings;
use vinylkeeper_infrastructure::exchange_rates::DEFAULT_EXCHANGE_RATES_URL;
use vinylkeeper_infrastructure::geocoding::DEFAULT_NOMINATIM_URL;
use vinylkeeper_infrastructure::jwt::TokenLifetimes;
use vinylkeeper_infrastructure::mail::MailSettings;

/// EMAIL_TOKEN_EXPIRE_MINUTES of config_env.py when unset: two days
const DEFAULT_EMAIL_TOKEN_MINUTES: i64 = 2880;

/// Relative to the working directory, see CoverSettings
const DEFAULT_IMAGE_CACHE_DIR: &str = "cache/images";

/// Same port as the FastAPI backend, so NGINX does not change at the switch
const DEFAULT_BIND_ADDR: &str = "0.0.0.0:8000";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Settings {
    /// development, local, test or production
    pub app_env: String,
    pub bind_addr: SocketAddr,
    pub allowed_origins: Vec<String>,
    pub db: DbSettings,
    /// Folder of public_key.pem and private_key.pem. Rust only, so set in the environment of the
    /// container and never in the .env shared with the Python backend, which refuses unknown keys.
    pub jwt_keys_dir: PathBuf,
    pub tokens: TokenLifetimes,
    pub cookies: CookieSettings,
    /// CSRF_ENFORCE, true by default. False only logs the requests that would be refused.
    pub csrf_enforce: bool,
    /// SMTP_PORT is not read: smtplib.SMTP_SSL ignores it, the port comes with SMTP_SERVER
    pub mail: MailSettings,
    /// NOMINATIM_URL, the search endpoint of the geocoder. Rust only, like JWT_KEYS_DIR. Unset:
    /// the public Nominatim that Python has in its code.
    pub nominatim_url: String,
    /// PRICE_MAX_AGE_DAYS and PRICE_REFRESH_INTERVAL_DAYS, both required
    pub prices: PricePolicy,
    /// DISCOGS_API_URL, DISCOGS_API_KEY and USER_AGENT, all required
    pub discogs: DiscogsSettings,
    /// ALBUM_ENRICHMENT_ENABLED, true by default: the Discogs enrichment of an album just added
    pub album_enrichment_enabled: bool,
    /// EXCHANGE_RATES_URL, the rates of the ECB. Rust only, like NOMINATIM_URL. Unset: the
    /// frankfurter.dev address Python has in its code.
    pub exchange_rates_url: String,
    /// IMAGE_CACHE_DIR and IMAGE_CACHE_LIFETIME_SECONDS
    pub covers: CoverSettings,
    /// DISCOGS_CONSUMER_KEY, DISCOGS_CONSUMER_SECRET and the two OAuth callbacks, empty when
    /// unset: connecting a Discogs account is then "not available"
    pub discogs_oauth: OAuthSettings,
    /// DISCOGS_TOKEN_KEY, the Fernet key of the members' Discogs tokens, empty when unset
    pub discogs_token_key: String,
}

/// The disk cache of the cover proxy
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CoverSettings {
    /// IMAGE_CACHE_DIR. Unset: cache/images under the working directory, which in the container
    /// (WORKDIR /app) is the /app/cache/images of Python and its volume.
    pub cache_dir: PathBuf,
    /// IMAGE_CACHE_LIFETIME_SECONDS, required and positive: how long a cover stays on disk, then
    /// in the browser
    pub lifetime_seconds: u32,
}

/// Attributes of the session cookies (_set_cookie in app/utils/auth_utils/auth.py)
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CookieSettings {
    /// Secure and SameSite=None outside development, local and test
    pub secure: bool,
    /// COOKIE_DOMAIN, only used on secure cookies
    pub domain: Option<String>,
    /// ACCESS_TOKEN_EXPIRE_MINUTES in seconds, the lifetime of the access_token cookie
    pub access_max_age: i64,
    /// REFRESH_TOKEN_EXPIRE_MINUTES in seconds, the lifetime of the refresh_token and csrf_token
    /// cookies
    pub refresh_max_age: i64,
}

#[derive(Debug, Error, PartialEq, Eq)]
pub enum ConfigError {
    #[error("{0} must be set")]
    Missing(&'static str),
    #[error("{name} is not valid: {value:?}")]
    Invalid { name: &'static str, value: String },
}

impl Settings {
    pub fn from_env() -> Result<Self, ConfigError> {
        Self::from_lookup(|name| std::env::var(name).ok())
    }

    /// Tests pass a map here, because real environment variables would leak between tests
    pub fn from_lookup(lookup: impl Fn(&str) -> Option<String>) -> Result<Self, ConfigError> {
        // An empty value (`APP_ENV=` in a .env) counts as missing
        let lookup = |name: &str| lookup(name).filter(|value| !value.trim().is_empty());
        let app_env = lookup("APP_ENV").ok_or(ConfigError::Missing("APP_ENV"))?;
        let bind_addr_text = lookup("BIND_ADDR").unwrap_or_else(|| DEFAULT_BIND_ADDR.to_owned());
        let bind_addr = bind_addr_text.parse().map_err(|_| ConfigError::Invalid {
            name: "BIND_ADDR",
            value: bind_addr_text.clone(),
        })?;
        // Entries are trimmed, as in app/core/security.py
        let allowed_origins = lookup("ALLOWED_ORIGINS")
            .ok_or(ConfigError::Missing("ALLOWED_ORIGINS"))?
            .split(',')
            .map(|origin| origin.trim().to_owned())
            .collect();
        let db = db_settings(&lookup)?;
        let algorithm = lookup("ALGORITHM").ok_or(ConfigError::Missing("ALGORITHM"))?;
        if algorithm != "RS256" {
            return Err(ConfigError::Invalid {
                name: "ALGORITHM",
                value: algorithm,
            });
        }
        let jwt_keys_dir =
            PathBuf::from(lookup("JWT_KEYS_DIR").ok_or(ConfigError::Missing("JWT_KEYS_DIR"))?);
        let access_minutes: i64 = minutes(&lookup, "ACCESS_TOKEN_EXPIRE_MINUTES")?;
        let refresh_minutes: i64 = minutes(&lookup, "REFRESH_TOKEN_EXPIRE_MINUTES")?;
        let email_minutes = match lookup("EMAIL_TOKEN_EXPIRE_MINUTES") {
            None => DEFAULT_EMAIL_TOKEN_MINUTES,
            Some(_) => minutes(&lookup, "EMAIL_TOKEN_EXPIRE_MINUTES")?,
        };
        let tokens = TokenLifetimes {
            access: time::Duration::minutes(access_minutes),
            refresh: time::Duration::minutes(refresh_minutes),
            email: time::Duration::minutes(email_minutes),
            reset: time::Duration::minutes(minutes(&lookup, "RESET_TOKEN_EXPIRE_MINUTES")?),
        };
        let secure = !matches!(
            app_env.to_lowercase().as_str(),
            "development" | "local" | "test"
        );
        let cookies = CookieSettings {
            secure,
            domain: lookup("COOKIE_DOMAIN").filter(|_| secure),
            access_max_age: access_minutes * 60,
            refresh_max_age: refresh_minutes * 60,
        };
        let csrf_enforce = flag(&lookup, "CSRF_ENFORCE")?;
        let album_enrichment_enabled = flag(&lookup, "ALBUM_ENRICHMENT_ENABLED")?;
        let required = |name: &'static str| lookup(name).ok_or(ConfigError::Missing(name));
        let mail = MailSettings {
            smtp_server: required("SMTP_SERVER")?,
            smtp_username: required("SMTP_USERNAME")?,
            smtp_password: required("SMTP_PASSWORD")?,
            from_address: required("SMTP_FROM_ADDRESS")?,
            frontend_url: required("FRONTEND_URL")?,
            admin_email: required("EMAIL_ADMIN")?,
            email_token_minutes: email_minutes,
        };
        let prices = PricePolicy {
            max_age_days: days(&lookup, "PRICE_MAX_AGE_DAYS")?,
            refresh_interval_days: days(&lookup, "PRICE_REFRESH_INTERVAL_DAYS")?,
        };
        let discogs = DiscogsSettings {
            api_url: required("DISCOGS_API_URL")?,
            api_key: required("DISCOGS_API_KEY")?,
            user_agent: required("USER_AGENT")?,
        };
        let lifetime_seconds: u32 = number(&lookup, "IMAGE_CACHE_LIFETIME_SECONDS")?;
        if lifetime_seconds == 0 {
            return Err(ConfigError::Invalid {
                name: "IMAGE_CACHE_LIFETIME_SECONDS",
                value: "0".to_owned(),
            });
        }
        let covers = CoverSettings {
            cache_dir: lookup("IMAGE_CACHE_DIR")
                .map_or_else(|| PathBuf::from(DEFAULT_IMAGE_CACHE_DIR), PathBuf::from),
            lifetime_seconds,
        };
        let optional = |name: &str| lookup(name).unwrap_or_default();
        let discogs_oauth = OAuthSettings {
            api_url: discogs.api_url.clone(),
            consumer_key: optional("DISCOGS_CONSUMER_KEY"),
            consumer_secret: optional("DISCOGS_CONSUMER_SECRET"),
            callback_url: optional("DISCOGS_OAUTH_CALLBACK_URL"),
            native_callback_url: optional("DISCOGS_OAUTH_NATIVE_CALLBACK_URL"),
        };
        Ok(Self {
            discogs_oauth,
            discogs_token_key: optional("DISCOGS_TOKEN_KEY"),
            covers,
            prices,
            discogs,
            album_enrichment_enabled,
            exchange_rates_url: lookup("EXCHANGE_RATES_URL")
                .unwrap_or_else(|| DEFAULT_EXCHANGE_RATES_URL.to_owned()),
            app_env,
            bind_addr,
            allowed_origins,
            db,
            jwt_keys_dir,
            tokens,
            cookies,
            csrf_enforce,
            mail,
            nominatim_url: lookup("NOMINATIM_URL")
                .unwrap_or_else(|| DEFAULT_NOMINATIM_URL.to_owned()),
        })
    }

    pub fn is_production(&self) -> bool {
        self.app_env.eq_ignore_ascii_case("production")
    }

    /// Compared as written, as send_new_user_registered_email does
    pub fn is_development(&self) -> bool {
        self.app_env == "development"
    }
}

/// All of them are required, as in config_env.py
fn db_settings(lookup: &impl Fn(&str) -> Option<String>) -> Result<DbSettings, ConfigError> {
    let url = lookup("DATABASE_URL").ok_or(ConfigError::Missing("DATABASE_URL"))?;
    let pool_size: u32 = number(lookup, "DB_POOL_SIZE")?;
    let max_overflow: u32 = number(lookup, "DB_MAX_OVERFLOW")?;
    let max_connections = pool_size.saturating_add(max_overflow);
    if max_connections == 0 {
        return Err(ConfigError::Invalid {
            name: "DB_POOL_SIZE",
            value: "0".to_owned(),
        });
    }
    Ok(DbSettings {
        url,
        max_connections,
        acquire_timeout: Duration::from_secs(number(lookup, "DB_POOL_TIMEOUT")?),
        max_lifetime: Duration::from_secs(number(lookup, "DB_POOL_RECYCLE")?),
        statement_timeout_ms: number(lookup, "DB_STATEMENT_TIMEOUT")?,
        lock_timeout_ms: number(lookup, "DB_LOCK_TIMEOUT")?,
    })
}

/// A lifetime in minutes, positive and at most a year, so that seconds and dates never overflow
fn minutes(
    lookup: &impl Fn(&str) -> Option<String>,
    name: &'static str,
) -> Result<i64, ConfigError> {
    let value: i64 = number(lookup, name)?;
    if !(1..=525_600).contains(&value) {
        return Err(ConfigError::Invalid {
            name,
            value: value.to_string(),
        });
    }
    Ok(value)
}

/// A number of days, positive (`Field(gt=0)`) and at most ten years, so that dates never overflow
fn days(lookup: &impl Fn(&str) -> Option<String>, name: &'static str) -> Result<i32, ConfigError> {
    let value: i32 = number(lookup, name)?;
    if !(1..=3650).contains(&value) {
        return Err(ConfigError::Invalid {
            name,
            value: value.to_string(),
        });
    }
    Ok(value)
}

/// A bool setting, true when unset
fn flag(lookup: &impl Fn(&str) -> Option<String>, name: &'static str) -> Result<bool, ConfigError> {
    match lookup(name) {
        None => Ok(true),
        Some(text) => python_bool(&text).ok_or(ConfigError::Invalid { name, value: text }),
    }
}

/// The strings pydantic reads as a bool, in any case
fn python_bool(text: &str) -> Option<bool> {
    match text.trim().to_lowercase().as_str() {
        "1" | "on" | "t" | "true" | "y" | "yes" => Some(true),
        "0" | "off" | "f" | "false" | "n" | "no" => Some(false),
        _ => None,
    }
}

fn number<T: FromStr>(
    lookup: &impl Fn(&str) -> Option<String>,
    name: &'static str,
) -> Result<T, ConfigError> {
    let text = lookup(name).ok_or(ConfigError::Missing(name))?;
    text.trim()
        .parse()
        .map_err(|_| ConfigError::Invalid { name, value: text })
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use super::*;

    /// Dummy values, none of them taken from production
    const BASE_VARS: &[(&str, &str)] = &[
        ("ALLOWED_ORIGINS", "https://example.org"),
        ("DATABASE_URL", "postgresql://user:password@db:5432/vk"),
        ("DB_POOL_SIZE", "2"),
        ("DB_MAX_OVERFLOW", "3"),
        ("DB_POOL_TIMEOUT", "7"),
        ("DB_POOL_RECYCLE", "600"),
        ("DB_STATEMENT_TIMEOUT", "4000"),
        ("DB_LOCK_TIMEOUT", "1000"),
        ("ALGORITHM", "RS256"),
        ("JWT_KEYS_DIR", "/tmp/keys"),
        ("ACCESS_TOKEN_EXPIRE_MINUTES", "20"),
        ("REFRESH_TOKEN_EXPIRE_MINUTES", "1440"),
        ("RESET_TOKEN_EXPIRE_MINUTES", "10"),
        ("COOKIE_DOMAIN", "example.org"),
        ("SMTP_SERVER", "smtp.example.org"),
        ("SMTP_USERNAME", "x"),
        ("SMTP_PASSWORD", "x"),
        ("SMTP_FROM_ADDRESS", "noreply@example.org"),
        ("FRONTEND_URL", "https://example.org"),
        ("EMAIL_ADMIN", "admin@example.org"),
        ("PRICE_MAX_AGE_DAYS", "3"),
        ("PRICE_REFRESH_INTERVAL_DAYS", "5"),
        ("DISCOGS_API_URL", "https://api.discogs.com"),
        ("DISCOGS_API_KEY", "x"),
        ("USER_AGENT", "VinylKeeper/1.0 (+https://example.org)"),
        ("IMAGE_CACHE_LIFETIME_SECONDS", "345600"),
    ];

    /// Builds settings from the given variables over BASE_VARS
    fn settings(vars: &[(&str, &str)]) -> Result<Settings, ConfigError> {
        let vars: HashMap<String, String> = BASE_VARS
            .iter()
            .chain(vars)
            .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
            .collect();
        Settings::from_lookup(|name| vars.get(name).cloned())
    }

    #[test]
    fn app_env_is_required() {
        assert_eq!(settings(&[]), Err(ConfigError::Missing("APP_ENV")));
    }

    #[test]
    fn allowed_origins_are_required() {
        assert_eq!(
            settings(&[("APP_ENV", "test"), ("ALLOWED_ORIGINS", "")]),
            Err(ConfigError::Missing("ALLOWED_ORIGINS"))
        );
    }

    #[test]
    fn allowed_origins_are_split_on_commas_and_trimmed() {
        let settings = settings(&[
            ("APP_ENV", "test"),
            (
                "ALLOWED_ORIGINS",
                "https://example.org, capacitor://localhost ",
            ),
        ])
        .unwrap();
        assert_eq!(
            settings.allowed_origins,
            ["https://example.org", "capacitor://localhost"]
        );
    }

    #[test]
    fn an_empty_app_env_counts_as_missing() {
        assert_eq!(
            settings(&[("APP_ENV", "")]),
            Err(ConfigError::Missing("APP_ENV"))
        );
        assert_eq!(
            settings(&[("APP_ENV", "  ")]),
            Err(ConfigError::Missing("APP_ENV"))
        );
    }

    #[test]
    fn the_pool_takes_the_size_and_the_overflow_of_sqlalchemy() {
        let db = settings(&[("APP_ENV", "test")]).unwrap().db;
        assert_eq!(db.max_connections, 5);
        assert_eq!(db.acquire_timeout, Duration::from_secs(7));
        assert_eq!(db.max_lifetime, Duration::from_secs(600));
        assert_eq!((db.statement_timeout_ms, db.lock_timeout_ms), (4000, 1000));
    }

    #[test]
    fn database_settings_are_required_and_checked() {
        assert_eq!(
            settings(&[("APP_ENV", "test"), ("DB_LOCK_TIMEOUT", "")]),
            Err(ConfigError::Missing("DB_LOCK_TIMEOUT"))
        );
        assert_eq!(
            settings(&[("APP_ENV", "test"), ("DB_POOL_SIZE", "six")]),
            Err(ConfigError::Invalid {
                name: "DB_POOL_SIZE",
                value: "six".to_owned()
            })
        );
        assert!(
            settings(&[
                ("APP_ENV", "test"),
                ("DB_POOL_SIZE", "0"),
                ("DB_MAX_OVERFLOW", "0")
            ])
            .is_err()
        );
    }

    #[test]
    fn cookies_are_secure_outside_development_like_python() {
        let production = settings(&[("APP_ENV", "production")]).unwrap().cookies;
        assert!(production.secure);
        assert_eq!(production.domain.as_deref(), Some("example.org"));
        assert_eq!(production.access_max_age, 1200);
        assert_eq!(production.refresh_max_age, 86_400);
        let test = settings(&[("APP_ENV", "Test")]).unwrap().cookies;
        assert!(!test.secure);
        assert_eq!(test.domain, None);
    }

    #[test]
    fn csrf_is_enforced_unless_switched_off() {
        assert!(settings(&[("APP_ENV", "test")]).unwrap().csrf_enforce);
        let off = settings(&[("APP_ENV", "test"), ("CSRF_ENFORCE", "False")]).unwrap();
        assert!(!off.csrf_enforce);
        assert!(settings(&[("APP_ENV", "test"), ("CSRF_ENFORCE", "maybe")]).is_err());
    }

    #[test]
    fn mail_settings_are_required_and_links_last_two_days_by_default() {
        let settings_ok = settings(&[("APP_ENV", "test")]).unwrap();
        assert_eq!(settings_ok.tokens.email, time::Duration::minutes(2880));
        assert_eq!(settings_ok.mail.email_token_minutes, 2880);
        assert_eq!(
            settings(&[("APP_ENV", "test"), ("SMTP_SERVER", "")]),
            Err(ConfigError::Missing("SMTP_SERVER"))
        );
        let short = settings(&[("APP_ENV", "test"), ("EMAIL_TOKEN_EXPIRE_MINUTES", "60")]).unwrap();
        assert_eq!(short.tokens.email, time::Duration::minutes(60));
    }

    #[test]
    fn discogs_settings_are_required() {
        let discogs = settings(&[("APP_ENV", "test")]).unwrap().discogs;
        assert_eq!(discogs.api_url, "https://api.discogs.com");
        assert_eq!(
            settings(&[("APP_ENV", "test"), ("USER_AGENT", "")]),
            Err(ConfigError::Missing("USER_AGENT"))
        );
    }

    #[test]
    fn enrichment_is_on_and_rates_come_from_frankfurter_by_default() {
        let defaults = settings(&[("APP_ENV", "test")]).unwrap();
        assert!(defaults.album_enrichment_enabled);
        assert_eq!(
            defaults.exchange_rates_url,
            "https://api.frankfurter.dev/v1/latest"
        );
        let off = settings(&[("APP_ENV", "test"), ("ALBUM_ENRICHMENT_ENABLED", "false")]).unwrap();
        assert!(!off.album_enrichment_enabled);
    }

    #[test]
    fn covers_need_a_positive_lifetime_and_default_to_the_python_folder() {
        let defaults = settings(&[("APP_ENV", "test")]).unwrap().covers;
        assert_eq!(defaults.cache_dir, PathBuf::from("cache/images"));
        assert_eq!(defaults.lifetime_seconds, 345_600);
        let elsewhere =
            settings(&[("APP_ENV", "test"), ("IMAGE_CACHE_DIR", "/data/covers")]).unwrap();
        assert_eq!(elsewhere.covers.cache_dir, PathBuf::from("/data/covers"));
        assert!(settings(&[("APP_ENV", "test"), ("IMAGE_CACHE_LIFETIME_SECONDS", "0")]).is_err());
        assert!(settings(&[("APP_ENV", "test"), ("IMAGE_CACHE_LIFETIME_SECONDS", "-1")]).is_err());
    }

    #[test]
    fn discogs_oauth_is_optional() {
        let unset = settings(&[("APP_ENV", "test")]).unwrap();
        assert_eq!(unset.discogs_oauth.consumer_key, "");
        assert_eq!(unset.discogs_token_key, "");
        assert_eq!(unset.discogs_oauth.api_url, "https://api.discogs.com");
        let set = settings(&[
            ("APP_ENV", "test"),
            ("DISCOGS_CONSUMER_KEY", "ck"),
            (
                "DISCOGS_OAUTH_NATIVE_CALLBACK_URL",
                "https://example.org/discogs/callback",
            ),
        ])
        .unwrap();
        assert_eq!(set.discogs_oauth.consumer_key, "ck");
        assert_eq!(
            set.discogs_oauth.native_callback_url,
            "https://example.org/discogs/callback"
        );
    }

    #[test]
    fn only_rs256_is_accepted() {
        assert_eq!(
            settings(&[("APP_ENV", "test"), ("ALGORITHM", "HS256")]),
            Err(ConfigError::Invalid {
                name: "ALGORITHM",
                value: "HS256".to_owned()
            })
        );
    }

    #[test]
    fn listens_on_the_fastapi_port_by_default() {
        let settings = settings(&[("APP_ENV", "test")]).unwrap();
        assert_eq!(settings.bind_addr.to_string(), "0.0.0.0:8000");
    }

    #[test]
    fn an_invalid_bind_addr_is_refused() {
        assert_eq!(
            settings(&[("APP_ENV", "test"), ("BIND_ADDR", "localhost")]),
            Err(ConfigError::Invalid {
                name: "BIND_ADDR",
                value: "localhost".to_owned()
            })
        );
    }

    #[test]
    fn production_is_recognised_whatever_the_case() {
        assert!(
            settings(&[("APP_ENV", "Production")])
                .unwrap()
                .is_production()
        );
        assert!(
            !settings(&[("APP_ENV", "development")])
                .unwrap()
                .is_production()
        );
    }
}
