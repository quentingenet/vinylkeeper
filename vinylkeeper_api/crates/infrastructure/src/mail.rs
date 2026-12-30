//! Mails sent over SMTP with implicit TLS (app/mails/client_mail.py). As smtplib.SMTP_SSL does,
//! SMTP_SERVER may carry its port (`host:port`), 465 otherwise, and a connection is opened for
//! each mail. One difference: the certificate of the server is verified here, smtplib does not.

use std::time::Duration;

use lettre::message::{Mailbox, MultiPart, SinglePart};
use lettre::transport::smtp::authentication::Credentials;
use lettre::{AsyncSmtpTransport, AsyncTransport, Message, Tokio1Executor};
use thiserror::Error;
use vinylkeeper_application::mail::{Mail, Mailer};
use vinylkeeper_domain::text::{mask_email, python_repr};

/// Without a timeout an unresponsive server would hold the task forever
const SMTP_TIMEOUT: Duration = Duration::from_secs(10);
const SMTPS_PORT: u16 = 465;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MailSettings {
    /// SMTP_SERVER, `host` or `host:port`
    pub smtp_server: String,
    pub smtp_username: String,
    pub smtp_password: String,
    pub from_address: String,
    /// FRONTEND_URL, where the links of the mails lead
    pub frontend_url: String,
    /// EMAIL_ADMIN, told about new members
    pub admin_email: String,
    /// EMAIL_TOKEN_EXPIRE_MINUTES, written in the mails
    pub email_token_minutes: i64,
}

#[derive(Debug, Error)]
pub enum MailSetupError {
    #[error("SMTP_FROM_ADDRESS is not a mail address: {0}")]
    From(lettre::address::AddressError),
    #[error("SMTP_SERVER has an invalid port: {0:?}")]
    Port(String),
    #[error("cannot set up TLS for SMTP_SERVER: {0}")]
    Tls(lettre::transport::smtp::Error),
}

#[derive(Debug, Error)]
enum SendError {
    #[error("invalid recipient: {0}")]
    Recipient(lettre::address::AddressError),
    #[error("cannot build the mail: {0}")]
    Build(lettre::error::Error),
    #[error("{0}")]
    Smtp(#[source] lettre::transport::smtp::Error),
}

#[derive(Clone)]
pub struct SmtpMailer {
    transport: AsyncSmtpTransport<Tokio1Executor>,
    from: Mailbox,
    /// Without its trailing slash, for the confirmation links
    frontend_url: String,
    /// As set: the reset link of reset_password.py is built from it unchanged
    raw_frontend_url: String,
    email_token_minutes: i64,
}

/// smtplib reads a port after the last colon when there is only one
fn host_and_port(server: &str) -> Result<(&str, u16), MailSetupError> {
    match server.split_once(':') {
        Some((host, port)) if !port.contains(':') => port
            .parse()
            .map(|port| (host, port))
            .map_err(|_| MailSetupError::Port(server.to_owned())),
        _ => Ok((server, SMTPS_PORT)),
    }
}

impl SmtpMailer {
    pub fn new(settings: &MailSettings) -> Result<Self, MailSetupError> {
        let from = settings
            .from_address
            .parse()
            .map_err(MailSetupError::From)?;
        let (host, port) = host_and_port(&settings.smtp_server)?;
        let transport = AsyncSmtpTransport::<Tokio1Executor>::relay(host)
            .map_err(MailSetupError::Tls)?
            .port(port)
            .credentials(Credentials::new(
                settings.smtp_username.clone(),
                settings.smtp_password.clone(),
            ))
            .timeout(Some(SMTP_TIMEOUT))
            .build();
        Ok(Self {
            transport,
            from,
            frontend_url: settings.frontend_url.trim_end_matches('/').to_owned(),
            raw_frontend_url: settings.frontend_url.clone(),
            email_token_minutes: settings.email_token_minutes,
        })
    }

    async fn deliver(&self, to: &str, subject: &str, html: String) -> Result<(), SendError> {
        let to: Mailbox = to.parse().map_err(SendError::Recipient)?;
        let message = Message::builder()
            .from(self.from.clone())
            .to(to)
            .subject(subject)
            .multipart(MultiPart::mixed().singlepart(SinglePart::html(html)))
            .map_err(SendError::Build)?;
        self.transport
            .send(message)
            .await
            .map(|_| ())
            .map_err(SendError::Smtp)
    }

    fn confirmation_link(&self, token: &str) -> String {
        format!("{}/confirm-email?token={token}", self.frontend_url)
    }

    fn expiry(&self) -> String {
        let hours = (self.email_token_minutes / 60).max(1);
        format!("{hours} hour{}", if hours > 1 { "s" } else { "" })
    }

    /// Subject and HTML body, as in app/mails/templates_mails
    fn render(&self, mail: Mail<'_>) -> (&'static str, String) {
        match mail {
            Mail::Welcome { username, token } => (
                "Welcome to Vinyl Keeper, please confirm your email",
                format!(
                    r#"<!DOCTYPE html>
    <html>
    <body>
        <p>Welcome to Vinyl Keeper, {username}!</p>
        <p>Thanks for joining. Please confirm your email address by clicking the link below:</p>
        <p><a href="{link}">Confirm my email address</a></p>
        <p>This link expires in {expiry}. You can ask for a new one from your settings.</p>
        <p>If you did not create a Vinyl Keeper account, please ignore this email.</p>
        <p>Happy digging,<br>The Vinyl Keeper Team</p>
        <br/>
        <p>Not needed to answer to this email.</p>
    </body>
    </html>"#,
                    username = escape(username),
                    link = self.confirmation_link(token),
                    expiry = self.expiry(),
                ),
            ),
            Mail::EmailConfirmation { username, token } => (
                "Confirm your email address",
                format!(
                    r#"<!DOCTYPE html>
    <html>
    <body>
        <p>Hello {username},</p>
        <p>Please confirm your email address by clicking the link below:</p>
        <p><a href="{link}">Confirm my email address</a></p>
        <p>This link expires in {expiry}.</p>
        <p>If you did not ask for this email, please ignore it.</p>
        <p>Best regards,<br>The Vinyl Keeper Team</p>
        <br/>
        <p>Not needed to answer to this email.</p>
    </body>
    </html>"#,
                    username = escape(username),
                    link = self.confirmation_link(token),
                    expiry = self.expiry(),
                ),
            ),
            Mail::NewUserRegistered {
                username,
                user_email,
            } => (
                "New user registered",
                format!(
                    r#"<!DOCTYPE html>
    <html>
    <body>
        <p>Hello Admin,</p>
        <p>A new user has registered:</p>
        <ul>
            <li><strong>Username:</strong> {username}</li>
            <li><strong>Email:</strong> {user_email}</li>
        </ul>
        <p>Best regards,<br>The Vinyl Keeper Team</p>
        <br/>
        <p>Not needed to answer to this email.</p>
    </body>
    </html>"#,
                    username = escape(username),
                    user_email = escape(user_email),
                ),
            ),
            Mail::PasswordReset { token } => (
                "Password reset",
                format!(
                    r#"<!DOCTYPE html>
    <html>
    <body>
        <p>Hello,</p>
        <p>Please click on the following link to reset your password :</p>
        <p><a href="{frontend}/reset-password?token={token}">Reset your password on Vinyl Keeper</a></p>
        <p>If you did not request a password reset, please ignore this email. This link expires in 15 minutes.</p>
        <p>Best regards,<br>The Vinyl Keeper Team</p>
        <br/>
        <p>Not needed to answer to this email.</p>
    </body>
    </html>"#,
                    frontend = self.raw_frontend_url,
                ),
            ),
            Mail::EmailChangeConfirmation {
                username,
                new_email,
                token,
            } => (
                "Confirm your new email address",
                format!(
                    r#"<!DOCTYPE html>
    <html>
    <body>
        <p>Hello {username},</p>
        <p>You asked to use {new_email} as the email address of your Vinyl Keeper account.
        Please confirm it by clicking the link below:</p>
        <p><a href="{link}">Confirm my new email address</a></p>
        <p>Until then, your current email address stays in use. This link expires in {expiry}.</p>
        <p>If you did not ask for this change, please ignore this email.</p>
        <p>Best regards,<br>The Vinyl Keeper Team</p>
        <br/>
        <p>Not needed to answer to this email.</p>
    </body>
    </html>"#,
                    username = escape(username),
                    new_email = escape(new_email),
                    link = self.confirmation_link(token),
                    expiry = self.expiry(),
                ),
            ),
            Mail::EmailChangeNotice {
                username,
                new_email,
            } => (
                "Email change requested on your Vinyl Keeper account",
                format!(
                    r#"<!DOCTYPE html>
    <html>
    <body>
        <p>Hello {username},</p>
        <p>A change of the email address of your Vinyl Keeper account to {new_email} was requested.
        It will only be applied once confirmed from that new address.</p>
        <p>If you did not ask for this change, please reset your password right away:
        this cancels the pending change and signs out every other session.</p>
        <p>Best regards,<br>The Vinyl Keeper Team</p>
        <br/>
        <p>Not needed to answer to this email.</p>
    </body>
    </html>"#,
                    username = escape(username),
                    new_email = escape(new_email),
                ),
            ),
            Mail::ContactMessage {
                username,
                email,
                user_id,
                subject,
                message,
                sent_at,
            } => (
                "Contact message from VinylKeeper user",
                format!(
                    r#"
    <html>
    <body>
        <h2>Contact Message from VinylKeeper User</h2>

        <h3>User Information:</h3>
        <ul>
            <li><strong>Username:</strong> {username}</li>
            <li><strong>Email:</strong> {email}</li>
            <li><strong>User ID:</strong> {user_id}</li>
        </ul>

        <h3>Message Details:</h3>
        <ul>
            <li><strong>Subject:</strong> {subject}</li>
            <li><strong>Message:</strong></li>
        </ul>

        <div style="background-color: #f5f5f5; padding: 15px; border-left: 4px solid #C9A726; margin: 10px 0;">
            {message}
        </div>

        <p><strong>Sent at:</strong> {sent_at}</p>

        <hr>
        <p style="color: #666; font-size: 12px;">
            This message was sent from the VinylKeeper application contact form.
        </p>
    </body>
    </html>
    "#,
                    username = escape(username),
                    email = escape(email),
                    subject = escape(subject),
                    message = escape(message).replace('\n', "<br>"),
                    sent_at = utc_seconds(sent_at),
                ),
            ),
            Mail::NewAtlasSpot {
                place_name,
                city,
                country,
                place_type,
                username,
                user_email,
                description,
            } => (
                "New Atlas spot requires moderation",
                format!(
                    r#"<!DOCTYPE html>
    <html>
    <body>
        <p>Hello Admin,</p>
        <p>A new spot has been suggested for the Atlas and requires moderation:</p>
        <ul>
            <li><strong>Spot name:</strong> {place_name}</li>
            <li><strong>Location:</strong> {city}, {country}</li>
            <li><strong>Type:</strong> {place_type}</li>
            {description}
            <li><strong>Submitted by:</strong> {username} ({user_email})</li>
        </ul>
        <p>Please review and approve or reject this suggestion in the admin panel.</p>
        <p>Best regards,<br>The Vinyl Keeper Team</p>
        <br/>
        <p>Not needed to answer to this email.</p>
    </body>
    </html>"#,
                    place_name = escape(place_name),
                    city = escape(city),
                    country = escape(country),
                    place_type = escape(place_type),
                    username = escape(username),
                    user_email = escape(user_email),
                    // An empty description is left out, as Python's falsy test does
                    description = description
                        .filter(|text| !text.is_empty())
                        .map(|text| format!(
                            "<li><strong>Description:</strong> {}</li>",
                            escape(text)
                        ))
                        .unwrap_or_default(),
                ),
            ),
            Mail::AtlasSpotReported {
                place_name,
                city,
                country,
                issues,
                username,
                user_email,
                comment,
            } => (
                "Atlas spot reported as wrong",
                format!(
                    r#"<!DOCTYPE html>
    <html>
    <body>
        <p>Hello Admin,</p>
        <p>A member reported wrong information on an Atlas spot:</p>
        <ul>
            <li><strong>Spot name:</strong> {place_name}</li>
            <li><strong>Location:</strong> {city}, {country}</li>
            <li><strong>Reported by:</strong> {username} ({user_email})</li>
        </ul>
        <p><strong>What is wrong:</strong></p>
        <ul>{issues}</ul>
        {comment}
        <p>You can fix the spot from the Reports tab of the admin panel.</p>
        <p>Best regards,<br>The Vinyl Keeper Team</p>
        <br/>
        <p>Not needed to answer to this email.</p>
    </body>
    </html>"#,
                    place_name = escape(place_name),
                    city = escape(city),
                    country = escape(country),
                    username = escape(username),
                    user_email = escape(user_email),
                    issues = issues
                        .iter()
                        .map(|issue| format!("<li>{}</li>", escape(issue.label())))
                        .collect::<String>(),
                    comment = comment
                        .filter(|text| !text.is_empty())
                        .map(|text| format!("<p><strong>Comment:</strong> {}</p>", escape(text)))
                        .unwrap_or_default(),
                ),
            ),
            Mail::AtlasSpotApproved {
                username,
                place_name,
                city,
                country,
            } => (
                "Your spot is now on the Vinyl Atlas",
                format!(
                    r#"<!DOCTYPE html>
    <html>
    <body>
        <p>Hello {username},</p>
        <p>Good news: the spot you suggested has been approved and is now on the Vinyl Atlas.</p>
        <ul>
            <li><strong>Spot name:</strong> {place_name}</li>
            <li><strong>Location:</strong> {city}, {country}</li>
        </ul>
        <p><a href="{frontend}/atlas">See it on the Vinyl Atlas</a></p>
        <p>Thanks for sharing it with the community.</p>
        <p>Happy digging,<br>The Vinyl Keeper Team</p>
        <br/>
        <p>Not needed to answer to this email.</p>
    </body>
    </html>"#,
                    username = escape(username),
                    place_name = escape(place_name),
                    city = escape(city),
                    country = escape(country),
                    frontend = self.frontend_url,
                ),
            ),
            Mail::CollectionReported {
                collection_id,
                collection_name,
                owner_username,
                reason,
                username,
                user_email,
                comment,
            } => (
                "Public collection reported",
                format!(
                    r#"<!DOCTYPE html>
    <html>
    <body>
        <p>Hello Admin,</p>
        <p>A member reported abuse in a public collection:</p>
        <ul>
            <li><strong>Collection:</strong> {collection_name} (#{collection_id})</li>
            <li><strong>Owner:</strong> {owner_username}</li>
            <li><strong>Reason:</strong> {reason}</li>
            <li><strong>Reported by:</strong> {username} ({user_email})</li>
        </ul>
        {comment}
        <p>You can check the collection from the Reports tab of the admin panel.</p>
        <p>Best regards,<br>The Vinyl Keeper Team</p>
        <br/>
        <p>Not needed to answer to this email.</p>
    </body>
    </html>"#,
                    collection_name = escape(collection_name),
                    owner_username = escape(owner_username),
                    reason = escape(reason.label()),
                    username = escape(username),
                    user_email = escape(user_email),
                    comment = comment
                        .filter(|text| !text.is_empty())
                        .map(|text| format!("<p><strong>Comment:</strong> {}</p>", escape(text)))
                        .unwrap_or_default(),
                ),
            ),
        }
    }
}

/// html.escape with quote=True
/// strftime("%Y-%m-%d %H:%M:%S UTC") of the contact form
fn utc_seconds(at: time::OffsetDateTime) -> String {
    let at = at.to_offset(time::UtcOffset::UTC);
    let (hour, minute, second) = at.to_hms();
    format!("{} {hour:02}:{minute:02}:{second:02} UTC", at.date())
}

fn escape(text: &str) -> String {
    let mut escaped = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '&' => escaped.push_str("&amp;"),
            '<' => escaped.push_str("&lt;"),
            '>' => escaped.push_str("&gt;"),
            '"' => escaped.push_str("&quot;"),
            '\'' => escaped.push_str("&#x27;"),
            _ => escaped.push(c),
        }
    }
    escaped
}

/// An operating system error as Python prints an OSError, `[Errno 111] Connection refused`,
/// any other error as it is
fn python_error_text(error: &(dyn std::error::Error + 'static)) -> String {
    let mut cause = Some(error);
    while let Some(current) = cause {
        if let Some(code) = current
            .downcast_ref::<std::io::Error>()
            .and_then(std::io::Error::raw_os_error)
        {
            let text = current.to_string();
            let suffix = format!(" (os error {code})");
            return format!(
                "[Errno {code}] {}",
                text.strip_suffix(&suffix).unwrap_or(&text)
            );
        }
        cause = current.source();
    }
    error.to_string()
}

impl Mailer for SmtpMailer {
    async fn send(&self, to: &str, mail: Mail<'_>) -> bool {
        // Recipient left out: no email addresses in the logs, the member concerned only
        let about = mail
            .about()
            .map(|username| format!(" (about {username})"))
            .unwrap_or_default();
        let (subject, html) = self.render(mail);
        match self.deliver(to, subject, html).await {
            Ok(()) => {
                tracing::info!("Activity: mail sent, {}{about}", python_repr(subject));
                true
            }
            Err(error) => {
                tracing::error!(
                    "{subject} - Error sending mail: {}",
                    mask_email(&python_error_text(&error))
                );
                false
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use vinylkeeper_domain::reports::{CollectionReason, PlaceIssue};

    use super::*;

    fn mailer() -> SmtpMailer {
        SmtpMailer::new(&MailSettings {
            smtp_server: "smtp.example.org".to_owned(),
            smtp_username: "x".to_owned(),
            smtp_password: "x".to_owned(),
            from_address: "Vinyl Keeper <noreply@example.org>".to_owned(),
            frontend_url: "https://example.org/".to_owned(),
            admin_email: "admin@example.org".to_owned(),
            email_token_minutes: 2880,
        })
        .unwrap()
    }

    #[test]
    fn the_port_may_follow_the_host() {
        assert_eq!(
            host_and_port("smtp.example.org").unwrap(),
            ("smtp.example.org", 465)
        );
        assert_eq!(
            host_and_port("127.0.0.1:2465").unwrap(),
            ("127.0.0.1", 2465)
        );
        assert!(host_and_port("smtp.example.org:abc").is_err());
    }

    #[test]
    fn templates_match_python() {
        let (subject, html) = mailer().render(Mail::Welcome {
            username: "<dj>",
            token: "abc.def.ghi",
        });
        assert_eq!(
            subject,
            "Welcome to Vinyl Keeper, please confirm your email"
        );
        assert!(html.contains("<p>Welcome to Vinyl Keeper, &lt;dj&gt;!</p>"));
        assert!(html.contains(r#"<a href="https://example.org/confirm-email?token=abc.def.ghi">"#));
        assert!(html.contains("This link expires in 48 hours."));
    }

    #[test]
    fn contact_messages_keep_their_lines() {
        let sent_at = time::OffsetDateTime::from_unix_timestamp(1_780_000_000).unwrap()
            + time::Duration::microseconds(123);
        let (subject, html) = mailer().render(Mail::ContactMessage {
            username: "dj",
            email: "dj@example.org",
            user_id: 7,
            subject: "<Hello>",
            message: "line 1\nline & 2",
            sent_at,
        });
        assert_eq!(subject, "Contact message from VinylKeeper user");
        assert!(html.contains("<li><strong>Subject:</strong> &lt;Hello&gt;</li>"));
        assert!(html.contains("line 1<br>line &amp; 2"));
        assert!(html.contains("<li><strong>User ID:</strong> 7</li>"));
        assert!(html.contains("<p><strong>Sent at:</strong> 2026-05-28 20:26:40 UTC</p>"));
    }

    #[test]
    fn a_spot_without_description_has_no_description_line() {
        let spot = |description| Mail::NewAtlasSpot {
            place_name: "Sofa <Records>",
            city: "Paris",
            country: "France",
            place_type: "shop",
            username: "dj",
            user_email: "dj@example.org",
            description,
        };
        let (subject, html) = mailer().render(spot(Some("Jazz & soul")));
        assert_eq!(subject, "New Atlas spot requires moderation");
        assert!(html.contains("<li><strong>Spot name:</strong> Sofa &lt;Records&gt;</li>"));
        assert!(html.contains("<li><strong>Description:</strong> Jazz &amp; soul</li>"));
        for description in [None, Some("")] {
            let (_, html) = mailer().render(spot(description));
            assert!(!html.contains("Description"));
        }
    }

    #[test]
    fn a_reported_spot_lists_its_issues_and_the_comment_if_any() {
        let issues = [PlaceIssue::Closed, PlaceIssue::Website];
        let report = |comment| Mail::AtlasSpotReported {
            place_name: "Sofa <Records>",
            city: "Paris",
            country: "France",
            issues: &issues,
            username: "dj",
            user_email: "dj@example.org",
            comment,
        };
        let (subject, html) = mailer().render(report(Some("Now a café & bar")));
        assert_eq!(subject, "Atlas spot reported as wrong");
        assert!(html.contains("<li><strong>Spot name:</strong> Sofa &lt;Records&gt;</li>"));
        assert!(html.contains(
            "<ul><li>Permanently closed</li><li>Website link is dead or outdated</li></ul>"
        ));
        assert!(html.contains("<p><strong>Comment:</strong> Now a café &amp; bar</p>"));
        let (_, html) = mailer().render(report(None));
        assert!(!html.contains("Comment"));
    }

    #[test]
    fn a_reported_collection_names_its_owner_and_the_reason() {
        let (subject, html) = mailer().render(Mail::CollectionReported {
            collection_id: 3,
            collection_name: "Deals <cheap>",
            owner_username: "bob",
            reason: CollectionReason::Spam,
            username: "alice",
            user_email: "alice@example.org",
            comment: None,
        });
        assert_eq!(subject, "Public collection reported");
        assert!(html.contains("<li><strong>Collection:</strong> Deals &lt;cheap&gt; (#3)</li>"));
        assert!(html.contains("<li><strong>Reason:</strong> Spam or advertising</li>"));
        assert!(!html.contains("Comment"));
    }

    #[test]
    fn an_approved_spot_tells_its_member_where_to_see_it() {
        let (subject, html) = mailer().render(Mail::AtlasSpotApproved {
            username: "digger",
            place_name: "Rock & Roll <Records>",
            city: "Lyon",
            country: "France",
        });
        assert_eq!(subject, "Your spot is now on the Vinyl Atlas");
        assert!(html.contains("<p>Hello digger,</p>"));
        assert!(
            html.contains("<li><strong>Spot name:</strong> Rock &amp; Roll &lt;Records&gt;</li>")
        );
        assert!(html.contains("<li><strong>Location:</strong> Lyon, France</li>"));
        assert!(html.contains(r#"<a href="https://example.org/atlas">"#));
    }

    #[test]
    fn the_reset_link_keeps_the_frontend_url_as_set() {
        let (_, html) = mailer().render(Mail::PasswordReset { token: "t" });
        assert!(html.contains(r#"href="https://example.org//reset-password?token=t""#));
    }

    #[test]
    fn short_lifetimes_read_as_one_hour() {
        let mut mailer = mailer();
        mailer.email_token_minutes = 30;
        assert_eq!(mailer.expiry(), "1 hour");
    }
}
