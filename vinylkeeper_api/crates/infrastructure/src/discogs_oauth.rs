//! The adapters of "Connect with Discogs": the Fernet key of the tokens, the OAuth endpoints of
//! Discogs, and the tables of app/repositories/discogs_connection_repository.py

use reqwest::header::{AUTHORIZATION, CONTENT_TYPE, USER_AGENT};
use sqlx::{FromRow, PgPool};
use time::{Duration, OffsetDateTime};
use vinylkeeper_application::discogs_oauth::{
    DiscogsConnection, DiscogsConnectionRepository, GatewayAnswer, OAuthGateway, PendingRequest,
    TokenCipher,
};
use vinylkeeper_application::error::AppError;
use vinylkeeper_domain::discogs_usage::DiscogsSource;

use crate::discogs::DiscogsHttp;

/// Fernet with DISCOGS_TOKEN_KEY, the key the Python backend encrypts with: tokens stored by one
/// are read by the other
pub struct FernetCipher(fernet::Fernet);

impl FernetCipher {
    /// None for an unset key. A key Fernet refuses leaves the connection "not available" instead
    /// of failing every request that reads a token; said once in the logs.
    pub fn from_key(key: &str) -> Option<Self> {
        if key.is_empty() {
            return None;
        }
        let cipher = fernet::Fernet::new(key).map(Self);
        if cipher.is_none() {
            tracing::error!(
                "DISCOGS_TOKEN_KEY is not a valid Fernet key: connecting a Discogs account is disabled"
            );
        }
        cipher
    }
}

impl TokenCipher for FernetCipher {
    fn encrypt(&self, value: &str) -> String {
        self.0.encrypt(value.as_bytes())
    }

    fn decrypt(&self, value: &str) -> Option<String> {
        let plain = self.0.decrypt(value).ok()?;
        String::from_utf8(plain).ok()
    }
}

/// The token and identity endpoints, on the HTTP client shared with the other Discogs calls
#[derive(Clone)]
pub struct DiscogsOAuthHttp {
    http: DiscogsHttp,
}

impl DiscogsOAuthHttp {
    pub fn new(http: DiscogsHttp) -> Self {
        Self { http }
    }

    async fn send(&self, request: reqwest::RequestBuilder) -> Result<GatewayAnswer, String> {
        let response = request
            .header(USER_AGENT, &self.http.settings().user_agent)
            .send()
            .await
            .map_err(|error| error.to_string())?;
        let status = response.status().as_u16();
        self.http.record(DiscogsSource::OAuth, &response);
        let body = response.text().await.map_err(|error| error.to_string())?;
        Ok(GatewayAnswer { status, body })
    }
}

impl OAuthGateway for DiscogsOAuthHttp {
    async fn post(&self, url: &str, authorization: &str) -> Result<GatewayAnswer, String> {
        let request = self
            .http
            .reqwest()
            .post(url)
            .header(AUTHORIZATION, authorization)
            .header(CONTENT_TYPE, "application/x-www-form-urlencoded");
        self.send(request).await
    }

    async fn get(&self, url: &str, authorization: &str) -> Result<GatewayAnswer, String> {
        let request = self
            .http
            .reqwest()
            .get(url)
            .header(AUTHORIZATION, authorization);
        self.send(request).await
    }
}

#[derive(FromRow)]
struct PendingRecord {
    user_id: i32,
    request_secret: String,
    expired: bool,
}

#[derive(FromRow)]
struct ConnectionRecord {
    discogs_username: String,
    connected_at: OffsetDateTime,
    access_token: String,
    access_secret: String,
}

#[derive(Clone)]
pub struct PgDiscogsConnectionRepository {
    pool: PgPool,
}

impl PgDiscogsConnectionRepository {
    pub fn new(pool: PgPool) -> Self {
        Self { pool }
    }
}

// Expired: created before `now() - lifetime`, the lifetime bound in whole seconds

impl DiscogsConnectionRepository for PgDiscogsConnectionRepository {
    async fn add_request(
        &self,
        request_token: &str,
        encrypted_secret: &str,
        user_id: i32,
        lifetime: Duration,
    ) -> Result<(), AppError> {
        let mut tx = self.pool.begin().await.map_err(AppError::unexpected)?;
        sqlx::query(
            "DELETE FROM discogs_oauth_requests \
             WHERE created_at < now() - $1::int8 * interval '1 second'",
        )
        .bind(lifetime.whole_seconds())
        .execute(&mut *tx)
        .await
        .map_err(AppError::unexpected)?;
        sqlx::query(
            "INSERT INTO discogs_oauth_requests (request_token, request_secret, user_id) \
             VALUES ($1, $2, $3)",
        )
        .bind(request_token)
        .bind(encrypted_secret)
        .bind(user_id)
        .execute(&mut *tx)
        .await
        .map_err(AppError::unexpected)?;
        tx.commit().await.map_err(AppError::unexpected)
    }

    async fn take_request(
        &self,
        request_token: &str,
        lifetime: Duration,
    ) -> Result<Option<PendingRequest>, AppError> {
        let row: Option<PendingRecord> = sqlx::query_as(
            "DELETE FROM discogs_oauth_requests WHERE request_token = $1 RETURNING user_id, \
             request_secret, created_at < now() - $2::int8 * interval '1 second' AS expired",
        )
        .bind(request_token)
        .bind(lifetime.whole_seconds())
        .fetch_optional(&self.pool)
        .await
        .map_err(AppError::unexpected)?;
        Ok(row.filter(|row| !row.expired).map(|row| PendingRequest {
            user_id: row.user_id,
            request_secret: row.request_secret,
        }))
    }

    async fn save_connection(
        &self,
        user_id: i32,
        discogs_user_id: i64,
        discogs_username: &str,
        encrypted_token: &str,
        encrypted_secret: &str,
    ) -> Result<(), AppError> {
        sqlx::query(
            "INSERT INTO discogs_connections \
             (user_id, discogs_user_id, discogs_username, access_token, access_secret) \
             VALUES ($1, $2, $3, $4, $5) \
             ON CONFLICT (user_id) DO UPDATE SET discogs_user_id = excluded.discogs_user_id, \
             discogs_username = excluded.discogs_username, access_token = excluded.access_token, \
             access_secret = excluded.access_secret, connected_at = now()",
        )
        .bind(user_id)
        .bind(discogs_user_id)
        .bind(discogs_username)
        .bind(encrypted_token)
        .bind(encrypted_secret)
        .execute(&self.pool)
        .await
        .map_err(AppError::unexpected)?;
        Ok(())
    }

    async fn connection(&self, user_id: i32) -> Result<Option<DiscogsConnection>, AppError> {
        let row: Option<ConnectionRecord> = sqlx::query_as(
            "SELECT discogs_username, connected_at, access_token, access_secret \
             FROM discogs_connections WHERE user_id = $1",
        )
        .bind(user_id)
        .fetch_optional(&self.pool)
        .await
        .map_err(AppError::unexpected)?;
        Ok(row.map(|row| DiscogsConnection {
            discogs_username: row.discogs_username,
            connected_at: row.connected_at,
            access_token: row.access_token,
            access_secret: row.access_secret,
        }))
    }

    async fn delete_connection(&self, user_id: i32) -> Result<bool, AppError> {
        let result = sqlx::query("DELETE FROM discogs_connections WHERE user_id = $1")
            .bind(user_id)
            .execute(&self.pool)
            .await
            .map_err(AppError::unexpected)?;
        Ok(result.rows_affected() > 0)
    }

    async fn username_of(&self, user_id: i32) -> Result<Option<String>, AppError> {
        sqlx::query_scalar("SELECT username FROM users WHERE id = $1")
            .bind(user_id)
            .fetch_optional(&self.pool)
            .await
            .map_err(AppError::unexpected)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The test vector of the Fernet specification (generate.json and verify.json)
    const SPEC_KEY: &str = "cw_0x689RpI-jtRR7oE8h_eQsKImvJapLeSbXpwF4e4=";
    /// A key made for these tests only
    const OTHER_KEY: &str = "9b2I0rl2bfeQIlMuS8D6NrnN-hTjdaZsVy-K4vrRlR0=";
    const SPEC_TOKEN: &str = "gAAAAAAdwJ6wAAECAwQFBgcICQoLDA0ODy021cpGVWKZ_eEwCGM4BLLF_5CV9dOPmrhuVUPgJobwOz7JcbmrR64jVmpU4IwqDA==";

    #[test]
    fn reads_the_tokens_of_the_specification() {
        let cipher = FernetCipher::from_key(SPEC_KEY).unwrap();
        assert_eq!(cipher.decrypt(SPEC_TOKEN).as_deref(), Some("hello"));
        let made = cipher.encrypt("access secret");
        assert_eq!(cipher.decrypt(&made).as_deref(), Some("access secret"));
    }

    /// Made by cryptography's Fernet, the library of the Python backend, with OTHER_KEY
    #[test]
    fn reads_the_tokens_of_the_python_backend() {
        let token = "gAAAAABrF7L4aoDlAt3yo0F6BruPxSlT4YIXESsP_qycxPRQcQFTBvYk9JXliVpdqZA0MJB89vYFbIVBmnvGDB-xS7QRE3HLr6KhAOQEt7xIQ1Gb_kahlUI=";
        let cipher = FernetCipher::from_key(OTHER_KEY).unwrap();
        assert_eq!(cipher.decrypt(token).as_deref(), Some("jeton d’accès é"));
    }

    #[test]
    fn a_token_of_another_key_or_tampered_is_refused() {
        let cipher = FernetCipher::from_key(SPEC_KEY).unwrap();
        let other = FernetCipher::from_key(OTHER_KEY).unwrap();
        assert_eq!(other.decrypt(SPEC_TOKEN), None);
        let mut tampered = SPEC_TOKEN.to_owned();
        tampered.replace_range(20..21, "C");
        assert_eq!(cipher.decrypt(&tampered), None);
        assert_eq!(cipher.decrypt("not a token"), None);
    }

    #[test]
    fn unset_and_invalid_keys_disable_the_connection() {
        assert!(FernetCipher::from_key("").is_none());
        assert!(FernetCipher::from_key("not a key").is_none());
        assert!(FernetCipher::from_key("c2hvcnQ=").is_none());
    }
}
