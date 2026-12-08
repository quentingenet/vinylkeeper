//! "Connect with Discogs" (DiscogsOAuthService of app/services/discogs_oauth_service.py).
//!
//! 1. start: VinylKeeper asks Discogs for a request token, kept for this member, and returns the
//!    Discogs page where the member authorizes the application.
//! 2. complete: Discogs sends the member back with that token and a verifier. VinylKeeper
//!    exchanges them for the member's access token, asks Discogs who the member is and keeps the
//!    connection. Imports then read the collection as that identity.
//!
//! The consumer secret and every token stay on the server; tokens are stored encrypted (Fernet,
//! the key of Python). Discogs has no revocation endpoint: disconnecting deletes them here.

use std::sync::Arc;

use serde_json::{Map, Value};
use time::{Duration, OffsetDateTime};
use vinylkeeper_domain::discogs_oauth::{
    ACCESS_TOKEN_PATH, IDENTITY_PATH, REQUEST_LIFETIME_MINUTES, REQUEST_TOKEN_PATH, Signature,
    authorization_header, authorize_url, ios_callback, token_values,
};
use vinylkeeper_domain::text::python_repr;
use vinylkeeper_domain::user::Member;

use crate::discogs::Authorization;
use crate::error::AppError;
use crate::random_hex;

/// DISCOGS_CONSUMER_KEY, DISCOGS_CONSUMER_SECRET and the two callbacks, empty when unset as in
/// config_env.py. api_url is DISCOGS_API_URL, where the token endpoints are.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct OAuthSettings {
    pub api_url: String,
    pub consumer_key: String,
    pub consumer_secret: String,
    pub callback_url: String,
    pub native_callback_url: String,
}

/// The Fernet key of DISCOGS_TOKEN_KEY
pub trait TokenCipher: Send + Sync {
    fn encrypt(&self, value: &str) -> String;
    /// None when the token was not made with this key, or is not text
    fn decrypt(&self, value: &str) -> Option<String>;
}

/// An answer of Discogs: its status and its text
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GatewayAnswer {
    pub status: u16,
    pub body: String,
}

/// The token and identity endpoints. Every answer is counted under the source "oauth". The error
/// is a network failure, as httpx says it.
pub trait OAuthGateway: Send + Sync {
    fn post(
        &self,
        url: &str,
        authorization: &str,
    ) -> impl Future<Output = Result<GatewayAnswer, String>> + Send;
    fn get(
        &self,
        url: &str,
        authorization: &str,
    ) -> impl Future<Output = Result<GatewayAnswer, String>> + Send;
}

/// A request token waiting for the member's return, its secret encrypted
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PendingRequest {
    pub user_id: i32,
    pub request_secret: String,
}

/// The Discogs account a member connected, its tokens encrypted
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DiscogsConnection {
    pub discogs_username: String,
    pub connected_at: OffsetDateTime,
    pub access_token: String,
    pub access_secret: String,
}

/// discogs_connections and discogs_oauth_requests. Each method commits its own work.
pub trait DiscogsConnectionRepository: Send + Sync {
    /// Removes the requests older than the lifetime, then keeps this one
    fn add_request(
        &self,
        request_token: &str,
        encrypted_secret: &str,
        user_id: i32,
        lifetime: Duration,
    ) -> impl Future<Output = Result<(), AppError>> + Send;
    /// The request of this token if younger than the lifetime; deleted in any case (one use)
    fn take_request(
        &self,
        request_token: &str,
        lifetime: Duration,
    ) -> impl Future<Output = Result<Option<PendingRequest>, AppError>> + Send;
    /// One connection per member: connecting again replaces it, another account included
    fn save_connection(
        &self,
        user_id: i32,
        discogs_user_id: i64,
        discogs_username: &str,
        encrypted_token: &str,
        encrypted_secret: &str,
    ) -> impl Future<Output = Result<(), AppError>> + Send;
    fn connection(
        &self,
        user_id: i32,
    ) -> impl Future<Output = Result<Option<DiscogsConnection>, AppError>> + Send;
    fn delete_connection(
        &self,
        user_id: i32,
    ) -> impl Future<Output = Result<bool, AppError>> + Send;
    fn username_of(
        &self,
        user_id: i32,
    ) -> impl Future<Output = Result<Option<String>, AppError>> + Send;
}

/// Why a connection could not be completed (DiscogsOAuthError), the reason the front end shows
#[derive(Debug, thiserror::Error)]
pub enum OAuthFailure {
    #[error("unavailable")]
    Unavailable,
    #[error("refused")]
    Refused,
    #[error("expired")]
    Expired,
    /// The browser coming back is not the member who started
    #[error("session")]
    Session,
    /// What Python lets through as another exception: the database, or an identity answer
    /// that is not JSON
    #[error(transparent)]
    Unexpected(#[from] AppError),
}

impl OAuthFailure {
    pub fn reason(&self) -> &'static str {
        match self {
            Self::Unavailable => "unavailable",
            Self::Refused => "refused",
            Self::Expired => "expired",
            Self::Session => "session",
            Self::Unexpected(_) => "error",
        }
    }
}

/// DiscogsConnectionStatus
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConnectionStatus {
    pub available: bool,
    pub connected: bool,
    pub discogs_username: Option<String>,
    pub connected_at: Option<OffsetDateTime>,
}

/// The access token and secret of a member, decrypted, to sign their requests
#[derive(Clone, PartialEq, Eq)]
pub struct MemberCredentials {
    pub token: String,
    pub secret: String,
}

impl std::fmt::Debug for MemberCredentials {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("MemberCredentials(..)")
    }
}

pub struct DiscogsOAuthService<R, G, C> {
    repository: R,
    gateway: G,
    /// None when DISCOGS_TOKEN_KEY is unset or not a Fernet key
    cipher: Option<C>,
    settings: OAuthSettings,
}

impl<R, G, C> DiscogsOAuthService<R, G, C>
where
    R: DiscogsConnectionRepository,
    G: OAuthGateway,
    C: TokenCipher,
{
    pub fn new(repository: R, gateway: G, cipher: Option<C>, settings: OAuthSettings) -> Self {
        Self {
            repository,
            gateway,
            cipher,
            settings,
        }
    }

    /// What signing and storing tokens needs, whichever client asks
    fn cipher(&self) -> Option<&C> {
        let keys =
            !self.settings.consumer_key.is_empty() && !self.settings.consumer_secret.is_empty();
        self.cipher.as_ref().filter(|_| keys)
    }

    /// Connecting is possible for this client: the browser has its callback, the app its own
    pub fn available(&self, native: bool) -> bool {
        !self.callback(native).is_empty() && self.cipher().is_some()
    }

    fn callback(&self, native: bool) -> &str {
        if native {
            &self.settings.native_callback_url
        } else {
            &self.settings.callback_url
        }
    }

    /// The Discogs account the member connected, if any. No token ever leaves the server.
    pub async fn status(&self, member_id: i32, native: bool) -> Result<ConnectionStatus, AppError> {
        let connection = self.repository.connection(member_id).await?;
        Ok(ConnectionStatus {
            available: self.available(native),
            connected: connection.is_some(),
            discogs_username: connection.as_ref().map(|c| c.discogs_username.clone()),
            connected_at: connection.map(|c| c.connected_at),
        })
    }

    /// The Discogs page where the member authorizes VinylKeeper. ios: the iOS app, which comes
    /// back through the callback of the native app, marked app=ios.
    pub async fn start(
        &self,
        member: &Member,
        native: bool,
        ios: bool,
    ) -> Result<String, AppError> {
        let cipher = match self.cipher() {
            Some(cipher) if self.available(native) => cipher,
            _ => {
                return Err(external(
                    "Connecting a Discogs account is not available right now",
                ));
            }
        };
        let mut callback = self.callback(native).to_owned();
        if native && ios {
            callback = ios_callback(&callback);
        }
        let authorization = self.sign(None, "", Some(("oauth_callback", &callback)))?;
        let tokens = self
            .request_tokens(REQUEST_TOKEN_PATH, &authorization)
            .await
            .map_err(|failure| match failure {
                OAuthFailure::Unexpected(error) => error,
                _ => external("Discogs is not answering, please try again later"),
            })?;
        self.repository
            .add_request(
                &tokens.token,
                &cipher.encrypt(&tokens.secret),
                member.id,
                request_lifetime(),
            )
            .await?;
        Ok(authorize_url(&tokens.token))
    }

    /// The member is back from Discogs: their access token and identity are kept. Returns the
    /// Discogs username. browser_member is whoever's session came back (None: nobody); it must be
    /// the member who started, otherwise the authorization page of an attacker, sent to a victim,
    /// would link the victim's Discogs account to the attacker.
    pub async fn complete(
        &self,
        request_token: &str,
        verifier: &str,
        browser_member: Option<i32>,
    ) -> Result<String, OAuthFailure> {
        let cipher = self.cipher().ok_or(OAuthFailure::Unavailable)?;
        // One use: whatever happens next, this request token cannot serve again
        let pending = self
            .repository
            .take_request(request_token, request_lifetime())
            .await?
            .ok_or(OAuthFailure::Expired)?;
        if browser_member != Some(pending.user_id) {
            // Refused before any token is asked for: nothing of this Discogs account is kept
            let browser =
                browser_member.map_or_else(|| "nobody".to_owned(), |id| format!("user {id}"));
            tracing::warn!(
                "Discogs OAuth callback refused: request of user {}, browser session of {browser}",
                pending.user_id
            );
            return Err(OAuthFailure::Session);
        }
        let request_secret = cipher
            .decrypt(&pending.request_secret)
            .ok_or(OAuthFailure::Expired)?;
        let authorization = self.sign(
            Some(request_token),
            &request_secret,
            Some(("oauth_verifier", verifier)),
        )?;
        let access = self
            .request_tokens(ACCESS_TOKEN_PATH, &authorization)
            .await?;
        let (discogs_id, discogs_username) = self.identity(&access).await?;
        self.repository
            .save_connection(
                pending.user_id,
                discogs_id,
                &discogs_username,
                &cipher.encrypt(&access.token),
                &cipher.encrypt(&access.secret),
            )
            .await?;
        let who = self
            .repository
            .username_of(pending.user_id)
            .await?
            .unwrap_or_else(|| format!("user {}", pending.user_id));
        crate::activity!(
            who,
            "connected the Discogs account {}",
            python_repr(&discogs_username)
        );
        Ok(discogs_username)
    }

    /// The member refused on Discogs: their request is dropped
    pub async fn forget_request(&self, request_token: &str) -> Result<(), AppError> {
        self.repository
            .take_request(request_token, Duration::ZERO)
            .await
            .map(|_| ())
    }

    /// The tokens are deleted here; Discogs offers no revocation endpoint
    pub async fn disconnect(&self, member: &Member) -> Result<(), AppError> {
        if self.repository.delete_connection(member.id).await? {
            crate::activity!(member.username, "disconnected their Discogs account");
        }
        Ok(())
    }

    /// The Discogs username of the member's connection, if any, without its tokens
    pub async fn connected_username(&self, member_id: i32) -> Result<Option<String>, AppError> {
        Ok(self
            .repository
            .connection(member_id)
            .await?
            .map(|connection| connection.discogs_username))
    }

    /// (Discogs username, credentials) of the member's connection, None when there is none or
    /// it cannot be used: nothing configured to decrypt, or a key that changed
    async fn credentials_for(
        &self,
        member_id: i32,
    ) -> Result<Option<(String, MemberCredentials)>, AppError> {
        let Some(cipher) = self.cipher() else {
            return Ok(None);
        };
        let Some(connection) = self.repository.connection(member_id).await? else {
            return Ok(None);
        };
        match (
            cipher.decrypt(&connection.access_token),
            cipher.decrypt(&connection.access_secret),
        ) {
            (Some(token), Some(secret)) => Ok(Some((
                connection.discogs_username,
                MemberCredentials { token, secret },
            ))),
            _ => {
                // The encryption key changed: the member connects again
                tracing::error!("Discogs connection of user {member_id} cannot be decrypted");
                Ok(None)
            }
        }
    }

    /// (Discogs username, Authorization) of the member's connection: each call of the
    /// Authorization signs a request afresh with the member's credentials
    pub async fn authorization_for(
        &self,
        member_id: i32,
    ) -> Result<Option<(String, Authorization)>, AppError> {
        let Some((username, credentials)) = self.credentials_for(member_id).await? else {
            return Ok(None);
        };
        let consumer_key = self.settings.consumer_key.clone();
        let consumer_secret = self.settings.consumer_secret.clone();
        let authorization: Authorization = Arc::new(move || {
            sign(
                &consumer_key,
                &consumer_secret,
                Some(&credentials.token),
                &credentials.secret,
                None,
            )
            // No randomness from the system: the request goes unsigned and Discogs refuses it
            .unwrap_or_else(|error| {
                tracing::error!("Discogs request not signed: {error}");
                String::new()
            })
        });
        Ok(Some((username, authorization)))
    }

    fn sign(
        &self,
        token: Option<&str>,
        token_secret: &str,
        extra: Option<(&str, &str)>,
    ) -> Result<String, AppError> {
        sign(
            &self.settings.consumer_key,
            &self.settings.consumer_secret,
            token,
            token_secret,
            extra,
        )
    }

    /// A token request: Discogs answers with a form-encoded body
    async fn request_tokens(
        &self,
        path: &str,
        authorization: &str,
    ) -> Result<Tokens, OAuthFailure> {
        let url = format!("{}{path}", self.settings.api_url);
        let answer = self
            .gateway
            .post(&url, authorization)
            .await
            .map_err(|_| OAuthFailure::Unavailable)?;
        if answer.status != 200 {
            tracing::warn!("Discogs OAuth: {url} answered {}", answer.status);
            return Err(match answer.status {
                400 | 401 | 403 => OAuthFailure::Refused,
                _ => OAuthFailure::Unavailable,
            });
        }
        let values = token_values(&answer.body);
        let value = |name: &str| {
            values
                .iter()
                .find(|(key, _)| key == name)
                .map(|(_, value)| value.clone())
        };
        match (value("oauth_token"), value("oauth_token_secret")) {
            (Some(token), Some(secret)) => Ok(Tokens { token, secret }),
            _ => Err(OAuthFailure::Unavailable),
        }
    }

    /// Who the member is on Discogs: an int id and a username
    async fn identity(&self, access: &Tokens) -> Result<(i64, String), OAuthFailure> {
        let authorization = self.sign(Some(&access.token), &access.secret, None)?;
        let url = format!("{}{IDENTITY_PATH}", self.settings.api_url);
        let answer = self
            .gateway
            .get(&url, &authorization)
            .await
            .map_err(|_| OAuthFailure::Unavailable)?;
        if answer.status != 200 {
            return Err(OAuthFailure::Unavailable);
        }
        // response.json() raises on a body that is not JSON: not a DiscogsOAuthError
        let identity: Value = serde_json::from_str(&answer.body)
            .map_err(|error| OAuthFailure::Unexpected(AppError::unexpected(error)))?;
        let Value::Object(identity) = identity else {
            return Err(OAuthFailure::Unexpected(AppError::unexpected(NotAnObject)));
        };
        match (discogs_id(&identity), identity.get("username")) {
            (Some(id), Some(Value::String(username))) if !username.is_empty() => {
                Ok((id, username.clone()))
            }
            _ => Err(OAuthFailure::Unavailable),
        }
    }
}

struct Tokens {
    token: String,
    secret: String,
}

/// `isinstance(identity.get("id"), int)`: a JSON integer, or a bool, which Python counts as one
fn discogs_id(identity: &Map<String, Value>) -> Option<i64> {
    match identity.get("id")? {
        Value::Bool(flag) => Some(i64::from(*flag)),
        Value::Number(number) if !number.to_string().contains(['.', 'e', 'E']) => number.as_i64(),
        _ => None,
    }
}

#[derive(Debug, thiserror::Error)]
#[error("'list' object has no attribute 'get'")]
struct NotAnObject;

fn request_lifetime() -> Duration {
    Duration::minutes(REQUEST_LIFETIME_MINUTES)
}

/// A 500 with code 5002 and empty details
fn external(message: &str) -> AppError {
    AppError::ExternalService {
        message: message.to_owned(),
        details: Map::new(),
    }
}

/// The Authorization header of a request, with a fresh nonce and timestamp
fn sign(
    consumer_key: &str,
    consumer_secret: &str,
    token: Option<&str>,
    token_secret: &str,
    extra: Option<(&str, &str)>,
) -> Result<String, AppError> {
    let nonce = random_hex()?;
    Ok(authorization_header(&Signature {
        consumer_key,
        consumer_secret,
        token,
        token_secret,
        extra,
        nonce: &nonce,
        timestamp: OffsetDateTime::now_utc().unix_timestamp(),
    }))
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;

    use super::*;

    /// Encrypts by prefixing "enc:"
    struct Plain;

    impl TokenCipher for Plain {
        fn encrypt(&self, value: &str) -> String {
            format!("enc:{value}")
        }
        fn decrypt(&self, value: &str) -> Option<String> {
            value.strip_prefix("enc:").map(str::to_owned)
        }
    }

    /// user id, Discogs id, username, encrypted token and secret
    type Saved = (i32, i64, String, String, String);

    #[derive(Default)]
    struct Fakes {
        pending: Mutex<Option<PendingRequest>>,
        saved: Mutex<Vec<Saved>>,
        requests: Mutex<Vec<(String, String)>>,
        calls: Mutex<Vec<(String, String)>>,
        answers: Mutex<Vec<GatewayAnswer>>,
    }

    impl DiscogsConnectionRepository for &Fakes {
        async fn add_request(
            &self,
            token: &str,
            secret: &str,
            _: i32,
            _: Duration,
        ) -> Result<(), AppError> {
            self.requests
                .lock()
                .unwrap()
                .push((token.to_owned(), secret.to_owned()));
            Ok(())
        }
        async fn take_request(
            &self,
            _: &str,
            _: Duration,
        ) -> Result<Option<PendingRequest>, AppError> {
            Ok(self.pending.lock().unwrap().take())
        }
        async fn save_connection(
            &self,
            user_id: i32,
            discogs_user_id: i64,
            username: &str,
            token: &str,
            secret: &str,
        ) -> Result<(), AppError> {
            self.saved.lock().unwrap().push((
                user_id,
                discogs_user_id,
                username.to_owned(),
                token.to_owned(),
                secret.to_owned(),
            ));
            Ok(())
        }
        async fn connection(&self, _: i32) -> Result<Option<DiscogsConnection>, AppError> {
            Ok(None)
        }
        async fn delete_connection(&self, _: i32) -> Result<bool, AppError> {
            Ok(true)
        }
        async fn username_of(&self, _: i32) -> Result<Option<String>, AppError> {
            Ok(Some("alice".to_owned()))
        }
    }

    impl OAuthGateway for &Fakes {
        async fn post(&self, url: &str, authorization: &str) -> Result<GatewayAnswer, String> {
            self.answer(url, authorization)
        }
        async fn get(&self, url: &str, authorization: &str) -> Result<GatewayAnswer, String> {
            self.answer(url, authorization)
        }
    }

    impl Fakes {
        fn answer(&self, url: &str, authorization: &str) -> Result<GatewayAnswer, String> {
            self.calls
                .lock()
                .unwrap()
                .push((url.to_owned(), authorization.to_owned()));
            let mut answers = self.answers.lock().unwrap();
            if answers.is_empty() {
                return Err("connection refused".to_owned());
            }
            Ok(answers.remove(0))
        }

        fn answers(answers: &[(u16, &str)]) -> Self {
            Self {
                answers: Mutex::new(
                    answers
                        .iter()
                        .map(|(status, body)| GatewayAnswer {
                            status: *status,
                            body: (*body).to_owned(),
                        })
                        .collect(),
                ),
                ..Self::default()
            }
        }
    }

    fn settings() -> OAuthSettings {
        OAuthSettings {
            api_url: "https://api.discogs.test".to_owned(),
            consumer_key: "ck".to_owned(),
            consumer_secret: "cs".to_owned(),
            callback_url: "https://example.org/api/discogs-import/oauth/callback".to_owned(),
            native_callback_url: "https://example.org/discogs/callback".to_owned(),
        }
    }

    fn member() -> Member {
        Member {
            id: 7,
            user_uuid: "11111111-1111-4111-8111-111111111111".to_owned(),
            username: "alice".to_owned(),
            email: "alice@example.org".to_owned(),
            role: "user".to_owned(),
            is_superuser: false,
            is_active: true,
            is_accepted_terms: true,
            is_email_confirmed: true,
            number_of_connections: 0,
            token_version: 0,
            preferred_currency: vinylkeeper_domain::user::Currency::Eur,
            language: None,
            created_at: OffsetDateTime::UNIX_EPOCH,
        }
    }

    #[tokio::test]
    async fn start_keeps_the_encrypted_request_and_sends_to_discogs() {
        let fakes = Fakes::answers(&[(200, "oauth_token=rt&oauth_token_secret=rs")]);
        let service = DiscogsOAuthService::new(&fakes, &fakes, Some(Plain), settings());
        let url = service.start(&member(), true, true).await.unwrap();
        assert_eq!(
            url,
            "https://www.discogs.com/oauth/authorize?oauth_token=rt"
        );
        assert_eq!(
            *fakes.requests.lock().unwrap(),
            [("rt".to_owned(), "enc:rs".to_owned())]
        );
        let (called, authorization) = fakes.calls.lock().unwrap()[0].clone();
        assert_eq!(called, "https://api.discogs.test/oauth/request_token");
        assert!(authorization.contains(
            "oauth_callback=\"https%3A%2F%2Fexample.org%2Fdiscogs%2Fcallback%3Fapp%3Dios\""
        ));
        assert!(authorization.ends_with("oauth_signature=\"cs%26\""));
    }

    #[tokio::test]
    async fn start_needs_the_configuration_and_an_answer() {
        let fakes = Fakes::default();
        let service = DiscogsOAuthService::new(&fakes, &fakes, None::<Plain>, settings());
        assert!(!service.available(false));
        let error = service.start(&member(), false, false).await.unwrap_err();
        assert_eq!(
            error.to_string(),
            "Connecting a Discogs account is not available right now"
        );
        let service = DiscogsOAuthService::new(&fakes, &fakes, Some(Plain), settings());
        let error = service.start(&member(), false, false).await.unwrap_err();
        assert_eq!(
            error.to_string(),
            "Discogs is not answering, please try again later"
        );
    }

    #[tokio::test]
    async fn complete_keeps_the_identity_for_the_member_who_started() {
        let fakes = Fakes::answers(&[
            (200, "oauth_token=at&oauth_token_secret=as"),
            (200, r#"{"id": 123, "username": "alice_d"}"#),
        ]);
        *fakes.pending.lock().unwrap() = Some(PendingRequest {
            user_id: 7,
            request_secret: "enc:rs".to_owned(),
        });
        let service = DiscogsOAuthService::new(&fakes, &fakes, Some(Plain), settings());
        let username = service.complete("rt", "ver", Some(7)).await.unwrap();
        assert_eq!(username, "alice_d");
        assert_eq!(
            *fakes.saved.lock().unwrap(),
            [(
                7,
                123,
                "alice_d".to_owned(),
                "enc:at".to_owned(),
                "enc:as".to_owned()
            )]
        );
        let calls = fakes.calls.lock().unwrap();
        assert!(
            calls[0]
                .1
                .contains("oauth_token=\"rt\", oauth_verifier=\"ver\"")
        );
        assert!(calls[0].1.ends_with("oauth_signature=\"cs%26rs\""));
        assert_eq!(calls[1].0, "https://api.discogs.test/oauth/identity");
        assert!(calls[1].1.ends_with("oauth_signature=\"cs%26as\""));
    }

    #[tokio::test]
    async fn complete_refuses_another_browser_and_unknown_requests() {
        let fakes = Fakes::default();
        let service = DiscogsOAuthService::new(&fakes, &fakes, Some(Plain), settings());
        let failure = service.complete("rt", "v", Some(7)).await.unwrap_err();
        assert_eq!(failure.reason(), "expired");

        *fakes.pending.lock().unwrap() = Some(PendingRequest {
            user_id: 7,
            request_secret: "enc:rs".to_owned(),
        });
        let failure = service.complete("rt", "v", Some(8)).await.unwrap_err();
        assert_eq!(failure.reason(), "session");
        assert!(fakes.calls.lock().unwrap().is_empty());

        *fakes.pending.lock().unwrap() = Some(PendingRequest {
            user_id: 7,
            request_secret: "made with another key".to_owned(),
        });
        let failure = service.complete("rt", "v", Some(7)).await.unwrap_err();
        assert_eq!(failure.reason(), "expired");
    }

    #[tokio::test]
    async fn refusals_and_odd_identities_are_told_apart() {
        for (answers, reason) in [
            (vec![(401, "")], "refused"),
            (vec![(500, "")], "unavailable"),
            (vec![(200, "oauth_token=at")], "unavailable"),
            (
                vec![
                    (200, "oauth_token=at&oauth_token_secret=as"),
                    (200, r#"{"id": "1", "username": "x"}"#),
                ],
                "unavailable",
            ),
            (
                vec![
                    (200, "oauth_token=at&oauth_token_secret=as"),
                    (200, "<html>"),
                ],
                "error",
            ),
        ] {
            let fakes = Fakes::answers(&answers);
            *fakes.pending.lock().unwrap() = Some(PendingRequest {
                user_id: 7,
                request_secret: "enc:rs".to_owned(),
            });
            let service = DiscogsOAuthService::new(&fakes, &fakes, Some(Plain), settings());
            let failure = service.complete("rt", "v", Some(7)).await.unwrap_err();
            assert_eq!(failure.reason(), reason, "{answers:?}");
            assert!(fakes.saved.lock().unwrap().is_empty());
        }
    }
}
