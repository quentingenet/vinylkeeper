//! Tokens signed by the Python backend and the Rust API with the same RSA keys, read from the
//! folder that holds public_key.pem and private_key.pem (JWT_KEYS_DIR). Checked as PyJWT
//! checks them: RS256 only, `exp` and `nbf` when present, no leeway. Written as PyJWT writes
//! them, byte for byte apart from the values: header `{"alg":"RS256","typ":"JWT"}`, compact
//! claims in the order of app/utils/auth_utils/auth.py, `exp` last in whole seconds.

use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};

use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use jsonwebtoken::{Algorithm, DecodingKey, EncodingKey, Validation, decode};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use thiserror::Error;
use time::{Duration, OffsetDateTime};
use uuid::Uuid;
use vinylkeeper_application::auth::{
    AccessClaims, AccessTokenIssuer, AccessTokenVerifier, TokenRejection,
};
use vinylkeeper_application::credentials::{ResetClaims, ResetTokens};
use vinylkeeper_application::error::AppError;
use vinylkeeper_application::session::{RefreshClaims, RefreshTokens};
use vinylkeeper_application::signup::{EmailClaims, EmailTokenKind, EmailTokens};
use vinylkeeper_domain::user::Member;

const PUBLIC_KEY_FILE: &str = "public_key.pem";
const PRIVATE_KEY_FILE: &str = "private_key.pem";
const ACCESS_TYPE: &str = "access";
const REFRESH_TYPE: &str = "refresh";
const EMAIL_CONFIRM_TYPE: &str = "email_confirm";
const EMAIL_CHANGE_TYPE: &str = "email_change";
const RESET_TYPE: &str = "reset";
/// What PyJWT writes: its header keys sorted, no spaces
const PYJWT_HEADER: &str = r#"{"alg":"RS256","typ":"JWT"}"#;

#[derive(Debug, Error)]
pub enum JwtKeyError {
    #[error("cannot read {path}: {source}")]
    Read {
        path: PathBuf,
        source: std::io::Error,
    },
    #[error("{path} is not an RSA key in PEM: {source}")]
    Pem {
        path: PathBuf,
        source: jsonwebtoken::errors::Error,
    },
}

#[derive(Debug, Error)]
enum SigningError {
    #[error("cannot write the claims of a token: {0}")]
    Claims(#[from] serde_json::Error),
    #[error("cannot sign a token: {0}")]
    Signature(#[from] jsonwebtoken::errors::Error),
}

/// ACCESS_TOKEN_EXPIRE_MINUTES, REFRESH_TOKEN_EXPIRE_MINUTES, EMAIL_TOKEN_EXPIRE_MINUTES and
/// RESET_TOKEN_EXPIRE_MINUTES
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TokenLifetimes {
    pub access: Duration,
    pub refresh: Duration,
    pub email: Duration,
    pub reset: Duration,
}

#[derive(Clone)]
pub struct JwtKeys {
    decoding: DecodingKey,
    encoding: EncodingKey,
    validation: Validation,
    lifetimes: TokenLifetimes,
}

#[derive(Deserialize)]
struct Claims {
    sub: String,
    #[serde(rename = "type")]
    token_type: Option<String>,
    ver: Option<i64>,
    sid: Option<String>,
    jti: Option<String>,
}

/// The claims of a confirmation link (decode_email_token). A claim of another JSON type than
/// expected makes the token invalid: the API only signs strings and integers there.
#[derive(Deserialize)]
struct EmailTokenClaims {
    sub: Option<String>,
    #[serde(rename = "type")]
    token_type: Option<String>,
    email: Option<String>,
    cur: Option<String>,
    ver: Option<i64>,
}

/// Field order is the order of the claims dict in create_email_confirmation_token
#[derive(Serialize)]
struct EmailConfirmPayload<'a> {
    sub: &'a str,
    #[serde(rename = "type")]
    token_type: &'static str,
    email: &'a str,
    exp: i64,
}

/// Field order is the order of the claims dict in create_email_change_token
#[derive(Serialize)]
struct EmailChangePayload<'a> {
    sub: &'a str,
    #[serde(rename = "type")]
    token_type: &'static str,
    email: &'a str,
    cur: &'a str,
    ver: i32,
    exp: i64,
}

/// The claims of a reset link (verify_reset_token)
#[derive(Deserialize)]
struct ResetTokenClaims {
    sub: Option<String>,
    #[serde(rename = "type")]
    token_type: Option<String>,
    ver: Option<i64>,
}

/// Field order is the order of the claims dict in create_access_token
#[derive(Serialize)]
struct AccessPayload<'a> {
    sub: &'a str,
    #[serde(rename = "type")]
    token_type: &'static str,
    ver: i32,
    exp: i64,
}

/// Field order is the order of the claims dict in create_refresh_token
#[derive(Serialize)]
struct RefreshPayload<'a> {
    sub: &'a str,
    #[serde(rename = "type")]
    token_type: &'static str,
    ver: i32,
    sid: String,
    jti: &'a str,
    exp: i64,
}

fn read(path: PathBuf) -> Result<(Vec<u8>, PathBuf), JwtKeyError> {
    match fs::read(&path) {
        Ok(pem) => Ok((pem, path)),
        Err(source) => Err(JwtKeyError::Read { path, source }),
    }
}

impl JwtKeys {
    /// Both keys are loaded at startup, so a missing or broken key stops the API at once
    pub fn from_dir(dir: &Path, lifetimes: TokenLifetimes) -> Result<Self, JwtKeyError> {
        let (pem, path) = read(dir.join(PUBLIC_KEY_FILE))?;
        let decoding =
            DecodingKey::from_rsa_pem(&pem).map_err(|source| JwtKeyError::Pem { path, source })?;
        let (pem, path) = read(dir.join(PRIVATE_KEY_FILE))?;
        let encoding =
            EncodingKey::from_rsa_pem(&pem).map_err(|source| JwtKeyError::Pem { path, source })?;
        let mut validation = Validation::new(Algorithm::RS256);
        // PyJWT requires no claim, checks exp and nbf when present, and allows no clock skew
        validation.required_spec_claims = HashSet::new();
        validation.leeway = 0;
        validation.validate_nbf = true;
        Ok(Self {
            decoding,
            encoding,
            validation,
            lifetimes,
        })
    }

    fn decode(&self, token: &str, expected_type: &str) -> Result<Claims, TokenRejection> {
        let claims: Claims = self.decode_any(token)?;
        if claims.token_type.as_deref() != Some(expected_type) {
            return Err(TokenRejection::WrongType);
        }
        Ok(claims)
    }

    /// Signature and expiry checked, whatever the type
    fn decode_any<C: DeserializeOwned>(&self, token: &str) -> Result<C, TokenRejection> {
        decode::<C>(token, &self.decoding, &self.validation)
            .map(|data| data.claims)
            .map_err(|_| TokenRejection::Invalid)
    }

    /// header.payload.signature, each part in URL-safe base64 without padding
    fn sign(&self, payload: &impl Serialize) -> Result<String, AppError> {
        let sign = || -> Result<String, SigningError> {
            let header = URL_SAFE_NO_PAD.encode(PYJWT_HEADER);
            let claims = URL_SAFE_NO_PAD.encode(serde_json::to_vec(payload)?);
            let message = format!("{header}.{claims}");
            let signature =
                jsonwebtoken::crypto::sign(message.as_bytes(), &self.encoding, Algorithm::RS256)?;
            Ok(format!("{message}.{signature}"))
        };
        sign().map_err(AppError::unexpected)
    }
}

/// PyJWT turns the datetime into whole seconds since the epoch
fn expiry(now: OffsetDateTime, lifetime: Duration) -> i64 {
    (now + lifetime).unix_timestamp()
}

impl AccessTokenVerifier for JwtKeys {
    fn verify_access(&self, token: &str) -> Result<AccessClaims, TokenRejection> {
        let claims = self.decode(token, ACCESS_TYPE)?;
        Ok(AccessClaims {
            subject: claims.sub,
            version: claims.ver,
        })
    }
}

impl AccessTokenIssuer for JwtKeys {
    fn access_token(&self, member: &Member, now: OffsetDateTime) -> Result<String, AppError> {
        self.sign(&AccessPayload {
            sub: &member.user_uuid,
            token_type: ACCESS_TYPE,
            ver: member.token_version,
            exp: expiry(now, self.lifetimes.access),
        })
    }
}

impl RefreshTokens for JwtKeys {
    fn verify_refresh(&self, token: &str) -> Result<RefreshClaims, TokenRejection> {
        let claims = self.decode(token, REFRESH_TYPE)?;
        Ok(RefreshClaims {
            subject: claims.sub,
            version: claims.ver,
            session_id: claims.sid,
            jti: claims.jti,
        })
    }

    fn refresh_token(
        &self,
        member: &Member,
        session_id: Uuid,
        jti: &str,
        now: OffsetDateTime,
    ) -> Result<String, AppError> {
        self.sign(&RefreshPayload {
            sub: &member.user_uuid,
            token_type: REFRESH_TYPE,
            ver: member.token_version,
            sid: session_id.to_string(),
            jti,
            exp: expiry(now, self.lifetimes.refresh),
        })
    }

    fn refresh_lifetime(&self) -> Duration {
        self.lifetimes.refresh
    }
}

impl EmailTokens for JwtKeys {
    fn confirmation_token(&self, member: &Member, now: OffsetDateTime) -> Result<String, AppError> {
        self.sign(&EmailConfirmPayload {
            sub: &member.user_uuid,
            token_type: EMAIL_CONFIRM_TYPE,
            email: &member.email,
            exp: expiry(now, self.lifetimes.email),
        })
    }

    fn change_token(
        &self,
        member: &Member,
        new_email: &str,
        now: OffsetDateTime,
    ) -> Result<String, AppError> {
        self.sign(&EmailChangePayload {
            sub: &member.user_uuid,
            token_type: EMAIL_CHANGE_TYPE,
            email: new_email,
            cur: &member.email,
            ver: member.token_version,
            exp: expiry(now, self.lifetimes.email),
        })
    }

    fn verify_email_token(&self, token: &str) -> Result<EmailClaims, TokenRejection> {
        let claims: EmailTokenClaims = self.decode_any(token)?;
        let kind = match claims.token_type.as_deref() {
            Some(EMAIL_CONFIRM_TYPE) => EmailTokenKind::Confirm,
            Some(EMAIL_CHANGE_TYPE) => EmailTokenKind::Change,
            _ => return Err(TokenRejection::WrongType),
        };
        // An empty subject or email is no claim at all, as in Python
        let (Some(subject), Some(email)) = (
            claims.sub.filter(|sub| !sub.is_empty()),
            claims.email.filter(|email| !email.is_empty()),
        ) else {
            return Err(TokenRejection::Invalid);
        };
        Ok(EmailClaims {
            subject,
            kind,
            email,
            current_email: claims.cur,
            version: claims.ver,
        })
    }
}

impl ResetTokens for JwtKeys {
    fn reset_token(&self, member: &Member, now: OffsetDateTime) -> Result<String, AppError> {
        // Same claims and order as an access token, with the type "reset"
        self.sign(&AccessPayload {
            sub: &member.user_uuid,
            token_type: RESET_TYPE,
            ver: member.token_version,
            exp: expiry(now, self.lifetimes.reset),
        })
    }

    fn verify_reset(&self, token: &str) -> Result<ResetClaims, TokenRejection> {
        let claims: ResetTokenClaims = self.decode_any(token)?;
        if claims.token_type.as_deref() != Some(RESET_TYPE) {
            return Err(TokenRejection::WrongType);
        }
        let subject = claims
            .sub
            .filter(|sub| !sub.is_empty())
            .ok_or(TokenRejection::Invalid)?;
        Ok(ResetClaims {
            subject,
            version: claims.ver,
        })
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use std::process::Command;
    use std::sync::OnceLock;

    use serde_json::{Value, json};

    use super::*;

    const ALICE: &str = "11111111-1111-4111-8111-111111111111";

    /// The keys of the app and a key of someone else, made once with openssl
    fn keys_dir() -> &'static Path {
        static DIR: OnceLock<PathBuf> = OnceLock::new();
        DIR.get_or_init(|| {
            let dir = std::env::temp_dir().join(format!("vk-jwt-tests-{}", std::process::id()));
            fs::create_dir_all(&dir).unwrap();
            for name in [PRIVATE_KEY_FILE, "other_private_key.pem"] {
                let status = Command::new("openssl")
                    .args([
                        "genpkey",
                        "-algorithm",
                        "RSA",
                        "-pkeyopt",
                        "rsa_keygen_bits:2048",
                    ])
                    .arg("-out")
                    .arg(dir.join(name))
                    .status()
                    .unwrap();
                assert!(status.success(), "openssl genpkey failed");
            }
            let status = Command::new("openssl")
                .args(["pkey", "-pubout", "-in"])
                .arg(dir.join(PRIVATE_KEY_FILE))
                .arg("-out")
                .arg(dir.join(PUBLIC_KEY_FILE))
                .status()
                .unwrap();
            assert!(status.success(), "openssl pkey failed");
            dir
        })
    }

    fn keys() -> JwtKeys {
        let minutes = Duration::minutes(30);
        JwtKeys::from_dir(
            keys_dir(),
            TokenLifetimes {
                access: minutes,
                refresh: minutes,
                email: minutes,
                reset: minutes,
            },
        )
        .unwrap()
    }

    fn now() -> i64 {
        OffsetDateTime::now_utc().unix_timestamp()
    }

    fn part(value: &Value) -> String {
        URL_SAFE_NO_PAD.encode(value.to_string())
    }

    fn signed_with(
        key: &EncodingKey,
        algorithm: Algorithm,
        header: &Value,
        claims: &Value,
    ) -> String {
        let message = format!("{}.{}", part(header), part(claims));
        let signature = jsonwebtoken::crypto::sign(message.as_bytes(), key, algorithm).unwrap();
        format!("{message}.{signature}")
    }

    fn rs256(claims: &Value) -> String {
        let pem = fs::read(keys_dir().join(PRIVATE_KEY_FILE)).unwrap();
        let key = EncodingKey::from_rsa_pem(&pem).unwrap();
        signed_with(
            &key,
            Algorithm::RS256,
            &json!({"alg": "RS256", "typ": "JWT"}),
            claims,
        )
    }

    fn access(exp: i64) -> Value {
        json!({"sub": ALICE, "type": "access", "ver": 0, "exp": exp})
    }

    fn verdict(token: &str) -> Result<AccessClaims, TokenRejection> {
        keys().verify_access(token)
    }

    #[test]
    fn a_token_of_the_app_is_accepted() {
        let token = keys()
            .sign(&AccessPayload {
                sub: ALICE,
                token_type: ACCESS_TYPE,
                ver: 3,
                exp: now() + 60,
            })
            .unwrap();
        let claims = verdict(&token).unwrap();
        assert_eq!(claims.subject, ALICE);
        assert_eq!(claims.version, Some(3));
    }

    #[test]
    fn forged_tokens_are_refused() {
        let real = rs256(&access(now() + 60));
        let (header, rest) = real.split_once('.').unwrap();
        let signature = rest.rsplit_once('.').unwrap().1;

        let none = format!(
            "{}.{}.",
            part(&json!({"alg": "none", "typ": "JWT"})),
            part(&access(now() + 60))
        );
        // The public key is public: a HS256 token keyed with it must not pass for RS256
        let public = fs::read(keys_dir().join(PUBLIC_KEY_FILE)).unwrap();
        let hs256 = signed_with(
            &EncodingKey::from_secret(&public).unwrap(),
            Algorithm::HS256,
            &json!({"alg": "HS256", "typ": "JWT"}),
            &access(now() + 60),
        );
        let other_pem = fs::read(keys_dir().join("other_private_key.pem")).unwrap();
        let other_key = signed_with(
            &EncodingKey::from_rsa_pem(&other_pem).unwrap(),
            Algorithm::RS256,
            &json!({"alg": "RS256", "typ": "JWT"}),
            &access(now() + 60),
        );
        let mut someone_else = access(now() + 60);
        someone_else["sub"] = json!("22222222-2222-4222-8222-222222222222");
        let tampered = format!("{header}.{}.{signature}", part(&someone_else));
        let expired = rs256(&access(now() - 1));
        let mut early = access(now() + 60);
        early["nbf"] = json!(now() + 3600);
        let not_yet = rs256(&early);

        for (name, token) in [
            ("alg none", none),
            ("HS256 keyed with the public key", hs256),
            ("another key", other_key),
            ("tampered claims", tampered),
            ("expired", expired),
            ("nbf in the future", not_yet),
            ("not a token", "abc".to_owned()),
        ] {
            assert_eq!(verdict(&token), Err(TokenRejection::Invalid), "{name}");
        }
    }

    #[test]
    fn a_refresh_token_is_not_an_access_token() {
        let refresh = rs256(&json!({"sub": ALICE, "type": "refresh", "exp": now() + 60}));
        assert_eq!(verdict(&refresh), Err(TokenRejection::WrongType));
        let untyped = rs256(&json!({"sub": ALICE, "exp": now() + 60}));
        assert_eq!(verdict(&untyped), Err(TokenRejection::WrongType));
    }

    /// PyJWT requires no exp, so a token without one, signed with the private key, is accepted by
    /// both backends. Only the app can make one.
    #[test]
    fn a_token_without_exp_is_accepted_as_pyjwt_does() {
        let token = rs256(&json!({"sub": ALICE, "type": "access", "ver": 0}));
        assert!(verdict(&token).is_ok());
    }
}
