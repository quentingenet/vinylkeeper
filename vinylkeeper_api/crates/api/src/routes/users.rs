//! The account of the member signed in (app/endpoints/users.py, /me routes)

use axum::Json;
use axum::extract::State;
use serde::de::Error as _;
use serde::{Deserialize, Deserializer, Serialize};
use time::OffsetDateTime;
use vinylkeeper_domain::user::{Currency, Language, Member};

use crate::body::MemberJson;
use crate::cookies::SetCookies;
use crate::error::ApiError;
use crate::json::serialize_datetime;
use crate::routes::MessageResponse;
use crate::session::CurrentMember;
use crate::state::AppState;

// Fields in the order of the Pydantic schemas, which is the order of the JSON keys

#[derive(Serialize)]
pub struct UserMeResponse {
    username: String,
    user_uuid: String,
    is_admin: bool,
    is_tutorial_seen: bool,
    number_of_connections: i32,
    language: Option<&'static str>,
}

#[derive(Serialize)]
pub struct UserSettingsResponse {
    username: String,
    email: String,
    user_uuid: String,
    #[serde(serialize_with = "serialize_datetime")]
    created_at: OffsetDateTime,
    is_accepted_terms: bool,
    is_email_confirmed: bool,
    preferred_currency: &'static str,
    language: Option<&'static str>,
}

/// CurrencyUpdateRequest: extra keys refused, EUR or USD exactly
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CurrencyUpdateRequest {
    #[serde(deserialize_with = "currency")]
    currency: Currency,
}

/// LanguageUpdateRequest: the key is required, null included
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LanguageUpdateRequest {
    // With deserialize_with serde no longer reads a missing Option as None, so a body without
    // the key is refused as Pydantic refuses it
    #[serde(deserialize_with = "language")]
    language: Option<Language>,
}

fn currency<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Currency, D::Error> {
    let code = String::deserialize(deserializer)?;
    Currency::from_code(&code).ok_or_else(|| D::Error::custom("expected EUR or USD"))
}

fn language<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Option<Language>, D::Error> {
    match Option::<String>::deserialize(deserializer)? {
        None => Ok(None),
        Some(code) => Language::from_code(&code)
            .map(Some)
            .ok_or_else(|| D::Error::custom("expected en, fr, es, pt, de, it or null")),
    }
}

impl From<Member> for UserMeResponse {
    fn from(member: Member) -> Self {
        Self {
            is_admin: member.is_admin(),
            is_tutorial_seen: member.is_tutorial_seen(),
            username: member.username,
            user_uuid: member.user_uuid,
            number_of_connections: member.number_of_connections,
            language: member.language.map(Language::code),
        }
    }
}

impl From<Member> for UserSettingsResponse {
    fn from(member: Member) -> Self {
        Self {
            username: member.username,
            email: member.email,
            user_uuid: member.user_uuid,
            created_at: member.created_at,
            is_accepted_terms: member.is_accepted_terms,
            is_email_confirmed: member.is_email_confirmed,
            preferred_currency: member.preferred_currency.code(),
            language: member.language.map(Language::code),
        }
    }
}

pub async fn me(session: CurrentMember) -> (SetCookies, Json<UserMeResponse>) {
    (session.cookie, Json(session.member.into()))
}

pub async fn settings(session: CurrentMember) -> (SetCookies, Json<UserSettingsResponse>) {
    (session.cookie, Json(session.member.into()))
}

pub async fn set_currency(
    State(state): State<AppState>,
    request: MemberJson<CurrencyUpdateRequest>,
) -> Result<(SetCookies, Json<MessageResponse>), ApiError> {
    let MemberJson { session, body } = request;
    state
        .account
        .set_preferred_currency(&session.member, body.currency)
        .await?;
    let message = format!("Collection value shown in {}", body.currency.code());
    Ok((session.cookie, Json(MessageResponse::new(message))))
}

/// null follows the language of the device
pub async fn set_language(
    State(state): State<AppState>,
    request: MemberJson<LanguageUpdateRequest>,
) -> Result<(SetCookies, Json<MessageResponse>), ApiError> {
    let MemberJson { session, body } = request;
    state
        .account
        .set_language(&session.member, body.language)
        .await?;
    Ok((session.cookie, Json(MessageResponse::new("Language saved"))))
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::*;
    use crate::body::{RawBody, validate};

    fn parse<T: serde::de::DeserializeOwned>(value: Value) -> Result<T, ApiError> {
        validate(RawBody::Json(value))
    }

    #[test]
    fn the_language_key_is_required_but_may_be_null() {
        let parse = parse::<LanguageUpdateRequest>;
        assert_eq!(parse(json!({"language": null})).unwrap().language, None);
        assert_eq!(
            parse(json!({"language": "de"})).unwrap().language,
            Some(Language::De)
        );
        assert!(parse(json!({})).is_err());
        assert!(parse(json!({"language": "DE"})).is_err());
        assert!(parse(json!({"language": "de", "other": 1})).is_err());
    }

    #[test]
    fn the_currency_is_exact() {
        let parse = parse::<CurrencyUpdateRequest>;
        assert_eq!(
            parse(json!({"currency": "USD"})).unwrap().currency,
            Currency::Usd
        );
        assert!(parse(json!({"currency": "usd"})).is_err());
        assert!(parse(json!({"currency": 1})).is_err());
        assert!(parse(json!(["USD"])).is_err());
    }
}
