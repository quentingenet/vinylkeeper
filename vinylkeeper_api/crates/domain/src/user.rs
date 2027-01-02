//! Members of VinylKeeper, as their session and their account pages see them.

use time::OffsetDateTime;

/// The role an administrator has in the roles table (RoleEnum.ADMIN)
pub const ADMIN_ROLE: &str = "admin";

/// Currency the collection value is shown in. Prices are stored in EUR and converted.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Currency {
    Eur,
    Usd,
}

impl Currency {
    pub fn code(self) -> &'static str {
        match self {
            Self::Eur => "EUR",
            Self::Usd => "USD",
        }
    }

    /// The exact code, in upper case, as the Literal of the Python schemas accepts it
    pub fn from_code(code: &str) -> Option<Self> {
        match code {
            "EUR" => Some(Self::Eur),
            "USD" => Some(Self::Usd),
            _ => None,
        }
    }
}

/// Language of the interface. A member without one follows the language of their device.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Language {
    En,
    Fr,
    Es,
    Pt,
    De,
    It,
}

impl Language {
    pub fn code(self) -> &'static str {
        match self {
            Self::En => "en",
            Self::Fr => "fr",
            Self::Es => "es",
            Self::Pt => "pt",
            Self::De => "de",
            Self::It => "it",
        }
    }

    pub fn from_code(code: &str) -> Option<Self> {
        match code {
            "en" => Some(Self::En),
            "fr" => Some(Self::Fr),
            "es" => Some(Self::Es),
            "pt" => Some(Self::Pt),
            "de" => Some(Self::De),
            "it" => Some(Self::It),
            _ => None,
        }
    }
}

/// A row of the users table with the name of its role. The password hash stays in the database.
#[derive(Debug, Clone, PartialEq)]
pub struct Member {
    pub id: i32,
    /// Lower case with hyphens, as str(uuid) writes it
    pub user_uuid: String,
    pub username: String,
    pub email: String,
    pub role: String,
    pub is_superuser: bool,
    pub is_active: bool,
    pub is_accepted_terms: bool,
    pub is_email_confirmed: bool,
    pub number_of_connections: i32,
    pub token_version: i32,
    pub preferred_currency: Currency,
    pub language: Option<Language>,
    pub created_at: OffsetDateTime,
}

impl Member {
    /// An admin has the admin role and the superuser flag, both
    pub fn is_admin(&self) -> bool {
        self.role == ADMIN_ROLE && self.is_superuser
    }

    /// The tutorial is shown during the first two connections
    pub fn is_tutorial_seen(&self) -> bool {
        self.number_of_connections > 2
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn member(role: &str, is_superuser: bool) -> Member {
        Member {
            id: 1,
            user_uuid: "11111111-1111-4111-8111-111111111111".to_owned(),
            username: "alice".to_owned(),
            email: "alice@example.org".to_owned(),
            role: role.to_owned(),
            is_superuser,
            is_active: true,
            is_accepted_terms: true,
            is_email_confirmed: false,
            number_of_connections: 3,
            token_version: 0,
            preferred_currency: Currency::Eur,
            language: None,
            created_at: OffsetDateTime::UNIX_EPOCH,
        }
    }

    #[test]
    fn an_admin_needs_the_role_and_the_flag() {
        assert!(member("admin", true).is_admin());
        assert!(!member("admin", false).is_admin());
        assert!(!member("moderator", true).is_admin());
    }

    #[test]
    fn codes_are_exact() {
        assert_eq!(Currency::from_code("USD"), Some(Currency::Usd));
        assert_eq!(Currency::from_code("usd"), None);
        assert_eq!(Language::from_code("fr"), Some(Language::Fr));
        assert_eq!(Language::from_code("FR"), None);
    }
}
