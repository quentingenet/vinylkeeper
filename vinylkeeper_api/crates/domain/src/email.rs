//! Syntax of an email address, as validate_email of email_validator 2.3 checks it with the options
//! of app/schemas/user_schema.py: internationalized addresses accepted, no quoted local part, no
//! IP address after the @-sign, no display name. The DNS check of the domain is done elsewhere,
//! with I/O (MailDomains).
//!
//! The reasons are for the logs: a 422 only says "Validation error" (decision Q1).
//!
//! Known difference: email_validator encodes non-ASCII domains with IDNA 2008, the idna crate
//! with UTS 46. A few symbols (☃.com) pass here and fail there; such domains seldom receive mail.

use idna::uts46::{AsciiDenyList, DnsLength, Hyphens, Uts46};
use unicode_normalization::UnicodeNormalization;
use unicode_normalization::char::decompose_compatible;

use crate::unicode::major_category;

/// RFC 5321 4.5.3.1.3, in UTF-8 bytes
const EMAIL_MAX_LENGTH: usize = 254;
const DOMAIN_MAX_LENGTH: usize = 253;
const DNS_LABEL_MAX_LENGTH: usize = 63;

/// Domains that cannot receive mail from the internet, refused before any DNS lookup
const SPECIAL_USE_DOMAINS: [&str; 6] = ["arpa", "invalid", "local", "localhost", "onion", "test"];

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ValidEmail {
    /// The address stored: NFC local part, Unicode domain, all lower case (user_schema.py)
    pub address: String,
    /// The domain in ASCII (Punycode), for DNS
    pub ascii_domain: String,
    /// The domain in Unicode, for messages
    pub domain: String,
}

pub fn validate(email: &str) -> Result<ValidEmail, &'static str> {
    // A quote starts a quoted local part or a quoted display name, an angle bracket a display
    // name: none is allowed, and in any other place these characters are invalid as well
    if email.contains(['"', '<']) {
        return Err("quotes and display names are not allowed");
    }
    let (local, domain) = email
        .split_once('@')
        .ok_or("an email address must have an @-sign")?;

    check_local_part(local)?;
    let nfc_local: String = local.nfc().collect();
    if nfc_local != local {
        check_local_part(&nfc_local)?;
    }

    if domain.is_empty() {
        return Err("there must be something after the @-sign");
    }
    if domain.starts_with('[') && domain.ends_with(']') {
        return Err("an IP address after the @-sign is not allowed");
    }
    let (ascii_domain, unicode_domain) = check_domain(domain)?;

    let normalized = format!("{nfc_local}@{unicode_domain}");
    let ascii_form = format!("{nfc_local}@{ascii_domain}");
    if [email, &normalized, &ascii_form]
        .iter()
        .any(|form| form.len() > EMAIL_MAX_LENGTH)
    {
        return Err("the email address is too long");
    }
    Ok(ValidEmail {
        address: normalized.to_lowercase(),
        ascii_domain,
        domain: unicode_domain,
    })
}

/// RFC 5322 atext
fn is_atext(c: char) -> bool {
    c.is_ascii_alphanumeric() || "_!#$%&'*+-/=?^`{|}~".contains(c)
}

/// Atoms separated by single dots, without a dot at either end
fn is_dot_atom(text: &str, is_atom_char: impl Fn(char) -> bool) -> bool {
    text.split('.')
        .all(|atom| !atom.is_empty() && atom.chars().all(&is_atom_char))
}

fn check_local_part(local: &str) -> Result<(), &'static str> {
    if local.is_empty() {
        return Err("there must be something before the @-sign");
    }
    if is_dot_atom(local, is_atext) {
        return Ok(());
    }
    // RFC 6531 adds every non-ASCII character
    if is_dot_atom(local, |c| is_atext(c) || !c.is_ascii()) {
        return check_unsafe_chars(local);
    }
    Err("invalid characters before the @-sign")
}

/// Letters, numbers, punctuation and symbols. A mark is refused only at the start, since it
/// would combine with the character before. No space, separator or control character.
fn check_unsafe_chars(text: &str) -> Result<(), &'static str> {
    let unsafe_char = text
        .chars()
        .enumerate()
        .any(|(i, c)| match major_category(c) {
            'L' | 'N' | 'P' | 'S' => false,
            'M' => i == 0,
            _ => true,
        });
    if unsafe_char {
        Err("unsafe characters")
    } else {
        Ok(())
    }
}

/// ATEXT_HOSTNAME_INTL of email_validator
fn is_hostname_char(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '-' || c == '.' || !c.is_ascii()
}

/// uts46_valid_char of email_validator: characters the UTS 46 mapping would turn into something
/// unexpected, such as a dot
fn is_uts46_valid_char(c: char) -> bool {
    let code = u32::from(c);
    if (0x80..=0x9f).contains(&code) {
        return false;
    }
    if ((0x2010..=0x2060).contains(&code)
        && !(0x2024..=0x2026).contains(&code)
        && !(0x2028..=0x202e).contains(&code))
        || matches!(code, 0x00ad | 0x2064 | 0xff0e)
        || (0x200b..=0x200d).contains(&code)
        || (0x1bca0..=0x1bca3).contains(&code)
    {
        return true;
    }
    use unicode_general_category::GeneralCategory::*;
    if matches!(
        unicode_general_category::get_general_category(c),
        Format
            | Unassigned
            | PrivateUse
            | Surrogate
            | SpaceSeparator
            | LineSeparator
            | ParagraphSeparator
    ) {
        return false;
    }
    let mut decomposed = Vec::new();
    decompose_compatible(c, |part| decomposed.push(part));
    !(decomposed != [c] && decomposed.contains(&'.'))
}

/// RFC 952 and 1123 host names: letters, digits and inner hyphens
fn is_hostname_label(label: &str) -> bool {
    let bytes = label.as_bytes();
    match (bytes.first(), bytes.last()) {
        (Some(first), Some(last)) => {
            first.is_ascii_alphanumeric()
                && last.is_ascii_alphanumeric()
                && bytes
                    .iter()
                    .all(|b| b.is_ascii_alphanumeric() || *b == b'-')
        }
        _ => false,
    }
}

fn check_dot_atom_hostname(domain: &str) -> Result<(), &'static str> {
    if domain.starts_with(['.', '-']) || domain.ends_with(['.', '-']) {
        return Err("the domain cannot start or end with a period or a hyphen");
    }
    if domain.contains("..") || domain.contains(".-") || domain.contains("-.") {
        return Err("misplaced period or hyphen in the domain");
    }
    Ok(())
}

/// Two characters then two hyphens is the mark of an encoding: only Punycode's xn-- is allowed
fn has_reserved_hyphens(label: &str) -> bool {
    let mut chars = label.chars();
    let prefix: String = chars.by_ref().take(2).collect();
    prefix.chars().count() == 2
        && chars.as_str().starts_with("--")
        && !prefix.eq_ignore_ascii_case("xn")
}

/// The ASCII and the Unicode forms of the domain
fn check_domain(domain: &str) -> Result<(String, String), &'static str> {
    if !domain.chars().all(is_hostname_char) {
        return Err("invalid characters after the @-sign");
    }
    check_unsafe_chars(domain)?;
    if !domain.chars().all(is_uts46_valid_char) {
        return Err("invalid characters after the @-sign");
    }

    let uts46 = Uts46::new();
    let (mapped, result) =
        uts46.to_unicode(domain.as_bytes(), AsciiDenyList::EMPTY, Hyphens::Allow);
    result.map_err(|_| "the domain is not a valid IDNA name")?;
    if !mapped.chars().all(is_hostname_char) {
        return Err("invalid characters after the @-sign after Unicode normalization");
    }
    check_dot_atom_hostname(&mapped)?;
    if mapped.split('.').any(has_reserved_hyphens) {
        return Err("two characters followed by two hyphens in the domain");
    }

    let ascii = uts46
        .to_ascii(
            domain.as_bytes(),
            AsciiDenyList::EMPTY,
            Hyphens::Check,
            DnsLength::Ignore,
        )
        .map_err(|_| "the domain is not a valid IDNA name")?
        .into_owned();
    if !ascii.split('.').all(is_hostname_label) {
        return Err("invalid characters after the @-sign after IDNA encoding");
    }
    if ascii.len() > DOMAIN_MAX_LENGTH {
        return Err("the domain is too long");
    }
    if ascii
        .split('.')
        .any(|label| label.len() > DNS_LABEL_MAX_LENGTH)
    {
        return Err("a label of the domain is too long");
    }
    if !ascii.contains('.') {
        return Err("the domain should have a period");
    }
    if !ascii.ends_with(|c: char| c.is_ascii_alphabetic()) {
        return Err("the domain is not within a valid top-level domain");
    }
    if SPECIAL_USE_DOMAINS
        .iter()
        .any(|special| ascii == *special || ascii.ends_with(&format!(".{special}")))
    {
        return Err("the domain is a special-use or reserved name");
    }

    let (unicode, result) =
        uts46.to_unicode(ascii.as_bytes(), AsciiDenyList::EMPTY, Hyphens::Check);
    result.map_err(|_| "the domain is not valid IDNA")?;
    let unicode = unicode.into_owned();
    if !unicode.chars().all(is_hostname_char) {
        return Err("invalid characters after the @-sign");
    }
    check_unsafe_chars(&unicode)?;
    Ok((ascii, unicode))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn address(email: &str) -> Option<String> {
        validate(email).ok().map(|valid| valid.address)
    }

    /// Each one checked with email_validator 2.3 (check_deliverability=False) then .lower()
    #[test]
    fn valid_addresses_are_normalized_like_python() {
        let cases = [
            ("Alice@Example.ORG", "alice@example.org"),
            ("a.b+tag@sub.example.co.uk", "a.b+tag@sub.example.co.uk"),
            (
                "x!#$%&'*+/=?^_`{|}~-@example.com",
                "x!#$%&'*+/=?^_`{|}~-@example.com",
            ),
            ("élodie@exemple.fr", "élodie@exemple.fr"),
            ("e\u{301}lodie@exemple.fr", "élodie@exemple.fr"),
            ("user@BÜCHER.de", "user@bücher.de"),
            ("user@xn--bcher-kva.de", "user@bücher.de"),
            ("user@ｅｘａｍｐｌｅ.com", "user@example.com"),
            ("用户@例子.广告", "用户@例子.广告"),
        ];
        for (input, expected) in cases {
            assert_eq!(address(input).as_deref(), Some(expected), "{input}");
        }
    }

    #[test]
    fn the_ascii_domain_is_kept_for_dns() {
        let valid = validate("user@Bücher.DE").unwrap();
        assert_eq!(valid.ascii_domain, "xn--bcher-kva.de");
        assert_eq!(valid.domain, "bücher.de");
    }

    /// Each one refused by email_validator 2.3
    #[test]
    fn invalid_addresses_are_refused() {
        let long_local = format!("{}@example.com", "a".repeat(250));
        let long_label = format!("a@{}.com", "b".repeat(64));
        let cases = [
            "",
            "plain",
            "@example.com",
            "a@",
            "a@@example.com",
            "a@b@example.com",
            "\"quoted\"@example.com",
            "Name <a@example.com>",
            "a@[127.0.0.1]",
            ".a@example.com",
            "a.@example.com",
            "a..b@example.com",
            "a b@example.com",
            "a\u{a0}b@example.com",
            "a\u{200b}@example.com",
            "\u{301}a@example.com",
            "a@example",
            "a@example.123",
            "a@-example.com",
            "a@example-.com",
            "a@exa..mple.com",
            "a@exa_mple.com",
            "a@ab--cd.com",
            "a@xn--zz.com",
            "a@localhost",
            "a@mail.localhost",
            "a@site.test",
            "a@x.onion",
            "a@1.in-addr.arpa",
            "a@x.local",
            "a@x.invalid",
            "a＠example.com",
            "a@exa\u{2488}mple.com",
            "a@exa\u{85}mple.com",
            long_local.as_str(),
            long_label.as_str(),
        ];
        for input in cases {
            assert!(validate(input).is_err(), "{input} should be refused");
        }
    }

    #[test]
    fn reserved_hyphens_spare_punycode() {
        assert!(has_reserved_hyphens("ab--cd"));
        assert!(!has_reserved_hyphens("xn--cd"));
        assert!(!has_reserved_hyphens("XN--cd"));
        assert!(!has_reserved_hyphens("a--b"));
    }
}
