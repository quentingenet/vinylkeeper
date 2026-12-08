//! Rules of a new account (UserCreate in app/schemas/user_schema.py). The reasons are for the
//! logs: the client only gets a 422 "Validation error" (decision Q1).

use crate::text::python_strip;
use crate::unicode::{is_alpha, is_digit};

pub const USERNAME_MIN_LENGTH: usize = 2;
pub const USERNAME_MAX_LENGTH: usize = 50;
/// For a password being created or changed. Never checked at login: accounts made when the
/// minimum was 4 characters keep working until their owner chooses a new password.
pub const PASSWORD_MIN_LENGTH: usize = 8;
pub const PASSWORD_MAX_LENGTH: usize = 1024;
pub const TIMEZONE_MAX_LENGTH: usize = 100;
pub const DEFAULT_TIMEZONE: &str = "Europe/Paris";

/// The username as stored: trimmed, then lower case letters, digits, dots, hyphens and
/// underscores, with neither of the last three at either end. The length is checked before the
/// trim, as the Field constraints of Pydantic run before the validator.
pub fn username(raw: &str) -> Result<String, &'static str> {
    let length = raw.chars().count();
    if !(USERNAME_MIN_LENGTH..=USERNAME_MAX_LENGTH).contains(&length) {
        return Err("username must be between 2 and 50 characters");
    }
    let name = python_strip(raw);
    if name.chars().count() < USERNAME_MIN_LENGTH {
        return Err("username must contain at least 2 characters");
    }
    if !name
        .bytes()
        .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b"._-".contains(&b))
    {
        return Err("username has characters other than a-z, 0-9, dot, hyphen, underscore");
    }
    if name.starts_with(['.', '-', '_']) || name.ends_with(['.', '-', '_']) {
        return Err("username cannot start or end with dots, hyphens, or underscores");
    }
    Ok(name.to_owned())
}

/// A letter and a number, 8 characters at least. Any other character is allowed.
pub fn check_new_password(password: &str) -> Result<(), &'static str> {
    let length = password.chars().count();
    if length > PASSWORD_MAX_LENGTH {
        return Err("password is too long");
    }
    if length < PASSWORD_MIN_LENGTH {
        return Err("password must contain at least 8 characters");
    }
    if !password.chars().any(is_alpha) {
        return Err("password must contain at least one letter");
    }
    if !password.chars().any(is_digit) {
        return Err("password must contain at least one number");
    }
    Ok(())
}

/// Only the IANA form is checked (Area/City), not that the zone exists
pub fn check_timezone(timezone: &str) -> Result<(), &'static str> {
    if timezone.chars().count() > TIMEZONE_MAX_LENGTH {
        return Err("timezone is too long");
    }
    if !timezone.contains('/') {
        return Err("invalid timezone format");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn usernames_follow_the_python_rules() {
        assert_eq!(
            username(" dj.kool-herc_1 ").as_deref(),
            Ok("dj.kool-herc_1")
        );
        assert_eq!(username("ab").as_deref(), Ok("ab"));
        for refused in [
            "a", " a ", "Alice", "bob!", ".bob", "bob_", "élodie", "a b", "",
        ] {
            assert!(username(refused).is_err(), "{refused}");
        }
        assert!(username(&"a".repeat(51)).is_err());
        // 50 characters with the spaces: accepted, then trimmed
        assert_eq!(
            username(&format!(" {} ", "a".repeat(48))),
            Ok("a".repeat(48))
        );
    }

    #[test]
    fn passwords_need_a_letter_and_a_number() {
        assert!(check_new_password("abcdefg1").is_ok());
        assert!(check_new_password("motdepasse²").is_ok());
        assert!(check_new_password("ПАРОЛЬ٣٣٣").is_ok());
        for refused in ["abc1", "abcdefgh", "12345678", "        ", "½½½½½½½a"] {
            assert!(check_new_password(refused).is_err(), "{refused}");
        }
        assert!(check_new_password(&"a1".repeat(513)).is_err());
    }

    #[test]
    fn timezones_need_a_slash() {
        assert!(check_timezone("America/New_York").is_ok());
        assert!(check_timezone("UTC").is_err());
        assert!(check_timezone("").is_err());
    }
}
