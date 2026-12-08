//! Sign up and confirmation of the email address (register, confirm_email and
//! resend_email_confirmation in app/endpoints/users.py)

use axum::Json;
use axum::extract::State;
use axum::http::StatusCode;
use time::OffsetDateTime;

use serde::de::Error as _;
use serde::{Deserialize, Deserializer, Serialize};
use serde_json::Value;
use vinylkeeper_application::session::Client;
use vinylkeeper_application::signup::{MailDomains, NewAccount};
use vinylkeeper_domain::email::ValidEmail;
use vinylkeeper_domain::signup;

use crate::body::JsonBody;
use crate::cookies::SetCookies;
use crate::error::ApiError;
use crate::lax::bool_value;
use crate::logging::set_actor;
use crate::routes::MessageResponse;
use crate::routes::auth::{SessionTokens, at_most, client, session_tokens, web};
use crate::session::CurrentMember;
use crate::state::AppState;

/// UserCreate. Unknown keys are ignored. The DNS check of the email, a validator in Python, runs
/// in the handler once the rest of the form is valid: either way the answer is a 422.
#[derive(Deserialize)]
pub struct RegisterRequest {
    #[serde(deserialize_with = "username")]
    username: String,
    #[serde(deserialize_with = "email")]
    email: ValidEmail,
    #[serde(default = "default_timezone", deserialize_with = "timezone")]
    timezone: String,
    #[serde(default = "web", deserialize_with = "client")]
    client: Client,
    #[serde(deserialize_with = "new_password")]
    password: String,
    /// Missing reads as false, which is refused like any value other than true
    #[serde(default, deserialize_with = "lax_bool")]
    is_accepted_terms: bool,
}

#[derive(Serialize)]
pub struct RegisterResponse {
    #[serde(flatten)]
    tokens: SessionTokens,
    message: &'static str,
    #[serde(rename = "isLoggedIn")]
    is_logged_in: bool,
}

/// ConfirmEmailRequest
#[derive(Deserialize)]
pub struct ConfirmEmailRequest {
    #[serde(deserialize_with = "link_token")]
    token: String,
}

fn username<'de, D: Deserializer<'de>>(deserializer: D) -> Result<String, D::Error> {
    signup::username(&String::deserialize(deserializer)?).map_err(D::Error::custom)
}

pub(crate) fn email<'de, D: Deserializer<'de>>(deserializer: D) -> Result<ValidEmail, D::Error> {
    vinylkeeper_domain::email::validate(&at_most(deserializer, 255)?).map_err(D::Error::custom)
}

fn timezone<'de, D: Deserializer<'de>>(deserializer: D) -> Result<String, D::Error> {
    let timezone = String::deserialize(deserializer)?;
    signup::check_timezone(&timezone).map_err(D::Error::custom)?;
    Ok(timezone)
}

fn default_timezone() -> String {
    signup::DEFAULT_TIMEZONE.to_owned()
}

pub(crate) fn new_password<'de, D: Deserializer<'de>>(deserializer: D) -> Result<String, D::Error> {
    let password = String::deserialize(deserializer)?;
    signup::check_new_password(&password).map_err(D::Error::custom)?;
    Ok(password)
}

/// The bool of Pydantic in lax mode
fn lax_bool<'de, D: Deserializer<'de>>(deserializer: D) -> Result<bool, D::Error> {
    bool_value(&Value::deserialize(deserializer)?).ok_or_else(|| D::Error::custom("not a boolean"))
}

pub(crate) fn link_token<'de, D: Deserializer<'de>>(deserializer: D) -> Result<String, D::Error> {
    let token = at_most(deserializer, 2048)?;
    if token.is_empty() {
        return Err(D::Error::custom("the token is empty"));
    }
    Ok(token)
}

/// The account is usable at once, with a session as after a login. The welcome mail and the
/// notice to the admin leave after the response: a slow or failing SMTP never delays nor fails
/// the registration.
pub async fn register(
    State(state): State<AppState>,
    JsonBody(form): JsonBody<RegisterRequest>,
) -> Result<(StatusCode, SetCookies, Json<RegisterResponse>), ApiError> {
    // Enforced here too: the checkbox of the frontend alone can be bypassed
    if !form.is_accepted_terms {
        return Err(ApiError::validation());
    }
    if let Err(reason) = state.mail_domains.check(&form.email).await {
        return Err(ApiError::value_error(
            &["body", "email"],
            &format!("Invalid email format: {reason}"),
        ));
    }
    set_actor(form.username.as_str());
    let account = NewAccount {
        username: form.username,
        email: form.email.address,
        password: form.password,
        timezone: form.timezone,
    };
    let now = OffsetDateTime::now_utc();
    let member = state.signup.register(&account, now).await?;
    let refresh_token = state.sessions.open(&member, form.client, now).await?;
    let (cookies, tokens) = session_tokens(&state, &member, form.client, refresh_token)?;

    let signup = state.signup.clone();
    tokio::spawn(async move {
        signup
            .send_welcome(&member, OffsetDateTime::now_utc())
            .await;
        signup.notify_admin(&member).await;
    });

    let response = RegisterResponse {
        tokens,
        message: "User registered successfully",
        is_logged_in: true,
    };
    Ok((StatusCode::CREATED, cookies, Json(response)))
}

/// Applies a confirmation link (registration or email change). No session needed: the link is
/// opened from the mail, maybe on another device.
pub async fn confirm_email(
    State(state): State<AppState>,
    JsonBody(request): JsonBody<ConfirmEmailRequest>,
) -> Result<Json<MessageResponse>, ApiError> {
    state.signup.confirm_email(&request.token).await?;
    Ok(Json(MessageResponse::new("Email address confirmed")))
}

pub async fn resend_confirmation(
    State(state): State<AppState>,
    session: CurrentMember,
) -> Result<(SetCookies, Json<MessageResponse>), ApiError> {
    let message = if state
        .signup
        .resend_confirmation(&session.member, OffsetDateTime::now_utc())
        .await?
    {
        "A confirmation link has been sent to your email address"
    } else {
        "Your email address is already confirmed"
    };
    Ok((session.cookie, Json(MessageResponse::new(message))))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lax(value: Value) -> Option<bool> {
        lax_bool(value).ok()
    }

    /// The answers of Pydantic 2 for a bool field
    #[test]
    fn booleans_are_read_like_pydantic() {
        use serde_json::json;
        for value in [
            json!(true),
            json!(1),
            json!(1.0),
            json!("TRUE"),
            json!("yes"),
            json!("t"),
        ] {
            assert_eq!(lax(value.clone()), Some(true), "{value}");
        }
        for value in [json!(false), json!(0), json!("off"), json!("N")] {
            assert_eq!(lax(value.clone()), Some(false), "{value}");
        }
        for value in [
            json!(2),
            json!(1.5),
            json!(" true"),
            json!(""),
            json!(null),
            json!([]),
        ] {
            assert_eq!(lax(value.clone()), None, "{value}");
        }
    }
}
