//! Argon2 password hashes, the ones argon2-cffi writes (app/core/security.py). A hash keeps its
//! algorithm, version and parameters, so each one is verified with its own. New hashes take the
//! parameters of PasswordHasher() in argon2-cffi 25: argon2id, m=65536, t=3, p=4, 32 bytes.

use std::sync::{Arc, OnceLock};

use argon2::password_hash::Error as HashError;
use argon2::{Algorithm, Argon2, Params, PasswordHasher, PasswordVerifier, Version};
use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use thiserror::Error;
use vinylkeeper_application::error::AppError;
use vinylkeeper_application::login::Passwords;

const M_COST_KIB: u32 = 65_536;
const T_COST: u32 = 3;
const P_COST: u32 = 4;
const OUTPUT_LEN: usize = 32;

#[derive(Debug, Error)]
enum PasswordError {
    /// argon2-cffi raises InvalidHashError on such a hash, which ends in a 500
    #[error("stored password hash cannot be read: {0}")]
    Unreadable(HashError),
    #[error("cannot hash a password: {0}")]
    Hashing(HashError),
    #[error("no randomness for a password: {0}")]
    Random(getrandom::Error),
    #[error("password task failed: {0}")]
    Task(#[from] tokio::task::JoinError),
}

/// Argon2 is slow on purpose and uses the CPU only, so it runs on the blocking threads of tokio
/// and the async workers keep serving other requests (asyncio.to_thread in Python).
#[derive(Clone, Default)]
pub struct Argon2Passwords {
    /// Hash of a random password, made on first use: what an email without account is checked
    /// against, so that the time of the answer does not tell whether the account exists
    unknown_account: Arc<OnceLock<String>>,
}

fn python_hasher() -> Result<Argon2<'static>, PasswordError> {
    let params = Params::new(M_COST_KIB, T_COST, P_COST, Some(OUTPUT_LEN))
        .map_err(|error| PasswordError::Hashing(error.into()))?;
    Ok(Argon2::new(Algorithm::Argon2id, Version::V0x13, params))
}

fn hash_blocking(password: &[u8]) -> Result<String, PasswordError> {
    python_hasher()?
        .hash_password(password)
        .map(|hash| hash.to_string())
        .map_err(PasswordError::Hashing)
}

/// True on the right password, false on a wrong one, an error on a hash that cannot be read
fn verify_blocking(hash: &str, password: &[u8]) -> Result<bool, PasswordError> {
    // The parameters given here are replaced by those of the hash
    match Argon2::default().verify_password(password, hash) {
        Ok(()) => Ok(true),
        Err(HashError::PasswordInvalid) => Ok(false),
        Err(error) => Err(PasswordError::Unreadable(error)),
    }
}

fn random_password() -> Result<String, PasswordError> {
    let mut bytes = [0u8; 32];
    getrandom::fill(&mut bytes).map_err(PasswordError::Random)?;
    Ok(URL_SAFE_NO_PAD.encode(bytes))
}

impl Argon2Passwords {
    pub fn new() -> Self {
        Self::default()
    }

    fn unknown_account_hash(&self) -> Result<String, PasswordError> {
        if let Some(hash) = self.unknown_account.get() {
            return Ok(hash.clone());
        }
        let hash = hash_blocking(random_password()?.as_bytes())?;
        // Two first logins at once may both compute one; the first stored is kept
        Ok(self.unknown_account.get_or_init(|| hash).clone())
    }
}

impl Passwords for Argon2Passwords {
    async fn verify(&self, hash: &str, password: &str) -> Result<bool, AppError> {
        let (hash, password) = (hash.to_owned(), password.to_owned());
        tokio::task::spawn_blocking(move || verify_blocking(&hash, password.as_bytes()))
            .await
            .map_err(PasswordError::from)
            .and_then(|result| result)
            .map_err(AppError::unexpected)
    }

    async fn verify_unknown_account(&self, password: &str) {
        let (passwords, password) = (self.clone(), password.to_owned());
        let result = tokio::task::spawn_blocking(move || {
            let hash = passwords.unknown_account_hash()?;
            verify_blocking(&hash, password.as_bytes())
        })
        .await
        .map_err(PasswordError::from)
        .and_then(|result| result);
        if let Err(error) = result {
            tracing::warn!("Unknown account check failed: {error}");
        }
    }

    async fn hash(&self, password: &str) -> Result<String, AppError> {
        let password = password.to_owned();
        tokio::task::spawn_blocking(move || hash_blocking(password.as_bytes()))
            .await
            .map_err(PasswordError::from)
            .and_then(|result| result)
            .map_err(AppError::unexpected)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Written by argon2-cffi 25.1 for "correct horse": PasswordHasher().hash, then
    /// low_level.hash_secret with the salt "saltsaltsaltsalt" and the default parameters, then
    /// with argon2i, m=1024, t=2, p=1
    const PYTHON_HASHES: [&str; 3] = [
        "$argon2id$v=19$m=65536,t=3,p=4$RXv9G3NIYC/U1nu06nWxLw$+aCZt52hMa0o8NGitg+0AzbxaPP7HxaptwZ2ZV3n3dM",
        "$argon2id$v=19$m=65536,t=3,p=4$c2FsdHNhbHRzYWx0c2FsdA$LeZbD3UAKvUcACx9il4XPtXtFiDX3/ScRE4eQjOYNyM",
        "$argon2i$v=19$m=1024,t=2,p=1$c2FsdHNhbHRzYWx0c2FsdA$k74KtOeXRC+Liob2I0b0MKFpIPhXAdb8cojiLViemA4",
    ];

    #[test]
    fn hashes_of_argon2_cffi_are_verified_with_their_own_parameters() {
        for hash in PYTHON_HASHES {
            assert!(verify_blocking(hash, b"correct horse").unwrap(), "{hash}");
            assert!(!verify_blocking(hash, b"wrong horse").unwrap(), "{hash}");
        }
    }

    /// cargo test --release -p vinylkeeper-infrastructure argon2_timing -- --ignored --nocapture
    /// argon2-cffi takes about 55 ms on the development machine
    #[test]
    #[ignore = "a measure, not a check"]
    fn argon2_timing() {
        let runs: u32 = 20;
        let start = std::time::Instant::now();
        for _ in 0..runs {
            assert!(verify_blocking(PYTHON_HASHES[0], b"correct horse").unwrap());
        }
        println!("argon2 verify: {:?} per run", start.elapsed() / runs);
    }

    #[test]
    fn an_unreadable_hash_is_an_error() {
        assert!(verify_blocking("not-a-hash", b"x").is_err());
    }

    #[test]
    fn new_hashes_have_the_python_parameters() {
        let hash = hash_blocking(b"secret").unwrap();
        assert!(
            hash.starts_with("$argon2id$v=19$m=65536,t=3,p=4$"),
            "{hash}"
        );
        assert!(verify_blocking(&hash, b"secret").unwrap());
    }
}
