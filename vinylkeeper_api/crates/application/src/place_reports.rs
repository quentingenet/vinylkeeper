//! Members report wrong information on a spot of the Atlas, and the admin fixes the spot from
//! the admin panel (app/services/place_report_service.py).

use std::future::Future;

use vinylkeeper_domain::moderation::ModeratedPlace;
use vinylkeeper_domain::reports::{PlaceIssue, PlaceReport};
use vinylkeeper_domain::user::Member;

use crate::error::AppError;
use crate::mail::{Mail, Mailer};
use crate::reports::{ReportRepository, ReportRules, Reports};
use crate::spots::{Geocoder, SpotChanges, SpotRepository, SpotUpdate, place_type_column};

/// A member reports at most that many spots a day: enough for real mistakes, not for spam
pub const RULES: ReportRules = ReportRules {
    max_per_day: 10,
    already_reported: "You already reported this spot: an admin will check it.",
    quota_exceeded: "You can report 10 spots a day. Please try again tomorrow.",
};

pub trait PlaceReportRepository: ReportRepository<Report = PlaceReport> {
    /// False when the member already has an open report of the spot, or any other constraint
    /// refuses the row: the same member reporting twice at once
    fn create(
        &self,
        place_id: i32,
        member_id: i32,
        issues: &[PlaceIssue],
        comment: Option<&str>,
    ) -> impl Future<Output = Result<bool, AppError>> + Send;

    /// A valid spot, published or not, as an admin corrects it
    fn place(
        &self,
        id: i32,
    ) -> impl Future<Output = Result<Option<ModeratedPlace>, AppError>> + Send;

    /// The spot leaves the map and its open reports are resolved, in one transaction. False when
    /// there is no valid spot.
    fn remove_place(
        &self,
        id: i32,
        admin_id: i32,
    ) -> impl Future<Output = Result<bool, AppError>> + Send;
}

/// A report as the member sends it, validated like PlaceReportCreate
#[derive(Debug, Clone, PartialEq)]
pub struct NewPlaceReport {
    /// Without duplicates, in the order sent
    pub issues: Vec<PlaceIssue>,
    /// Stripped, None when blank
    pub comment: Option<String>,
}

/// What the admin mail says about a report
#[derive(Debug, Clone, PartialEq)]
pub struct ReportNotice {
    pub place_id: i32,
    pub place_name: String,
    pub city: String,
    pub country: String,
    pub issues: Vec<PlaceIssue>,
    pub username: String,
    pub user_email: String,
    pub comment: Option<String>,
}

pub struct PlaceReportService<R, S, G, M> {
    reports: Reports<R>,
    spots: S,
    geocoder: G,
    mailer: M,
    /// EMAIL_ADMIN, told of every report
    admin_email: String,
}

impl<R, S, G, M> PlaceReportService<R, S, G, M>
where
    R: PlaceReportRepository,
    S: SpotRepository,
    G: Geocoder,
    M: Mailer,
{
    pub fn new(repository: R, spots: S, geocoder: G, mailer: M, admin_email: String) -> Self {
        Self {
            reports: Reports::new(repository, RULES),
            spots,
            geocoder,
            mailer,
            admin_email,
        }
    }

    pub fn reports(&self) -> &Reports<R> {
        &self.reports
    }

    /// Only a spot on the map can be reported. The mail for the admin is returned, to be sent
    /// after the response.
    pub async fn report(
        &self,
        member: &Member,
        place_id: i32,
        report: &NewPlaceReport,
    ) -> Result<ReportNotice, AppError> {
        let not_found = AppError::ResourceNotFound {
            resource: "Spot",
            id: i64::from(place_id),
        };
        let spot = self.spots.stored_spot(place_id).await?.ok_or(not_found)?;
        if !spot.is_moderated {
            return Err(AppError::ResourceNotFound {
                resource: "Spot",
                id: i64::from(place_id),
            });
        }
        self.reports.ensure_can_report(place_id, member.id).await?;
        let created = self
            .reports
            .repository()
            .create(
                place_id,
                member.id,
                &report.issues,
                report.comment.as_deref(),
            )
            .await?;
        if !created {
            return Err(self.reports.already_reported());
        }
        Ok(ReportNotice {
            place_id,
            place_name: spot.place.name,
            city: spot.place.city,
            country: spot.place.country,
            issues: report.issues.clone(),
            username: member.username.clone(),
            user_email: member.email.clone(),
            comment: report.comment.clone(),
        })
    }

    /// Never fails: the report is saved and the response gone
    pub async fn notify_admin(&self, notice: &ReportNotice) {
        let mail = Mail::AtlasSpotReported {
            place_name: &notice.place_name,
            city: &notice.city,
            country: &notice.country,
            issues: &notice.issues,
            username: &notice.username,
            user_email: &notice.user_email,
            comment: notice.comment.as_deref(),
        };
        if !self.mailer.send(&self.admin_email, mail).await {
            tracing::warn!(
                "Report email could not be sent for place_id={}",
                notice.place_id
            );
        }
    }

    /// The admin corrects a spot: published as is, without moderation. A new city or country
    /// without coordinates moves the pin to that city. Returns the spot and the names of the
    /// fields written, sorted, for the activity log.
    pub async fn correct(
        &self,
        place_id: i32,
        mut changes: SpotChanges,
    ) -> Result<(ModeratedPlace, Vec<&'static str>), AppError> {
        let stored = self
            .spots
            .stored_spot(place_id)
            .await?
            .ok_or(AppError::ResourceNotFound {
                resource: "Spot",
                id: i64::from(place_id),
            })?;
        // Null is not checked: the column refuses it when written
        let place_type_id = match changes.place_type_id {
            None => None,
            Some(None) => Some(None),
            Some(Some(id)) => match place_type_column(&self.spots, id).await? {
                Some(column_id) => Some(Some(column_id)),
                None => {
                    return Err(AppError::InvalidInput(format!(
                        "Spot type with ID {id} not found"
                    )));
                }
            },
        };
        let moved = differs(&changes.city, &stored.place.city)
            || differs(&changes.country, &stored.place.country);
        if moved && changes.latitude.is_none() && changes.longitude.is_none() {
            let city = sent_or(&changes.city, &stored.place.city);
            let country = sent_or(&changes.country, &stored.place.country);
            let (latitude, longitude) = self.locate(city, country).await?;
            changes.latitude = Some(Some(latitude));
            changes.longitude = Some(Some(longitude));
        }
        let fields = changes.sent();
        // SQLAlchemy writes nothing when no value changes: updated_at is kept
        if changes.differ_from(&stored) {
            let update = SpotUpdate {
                changes,
                place_type_id,
            };
            self.spots.update_spot(place_id, &update, None).await?;
        }
        let place =
            self.reports
                .repository()
                .place(place_id)
                .await?
                .ok_or(AppError::ResourceNotFound {
                    resource: "Spot",
                    id: i64::from(place_id),
                })?;
        Ok((place, fields))
    }

    /// A permanently closed spot leaves the map; its open reports are resolved
    pub async fn remove(&self, place_id: i32, admin_id: i32) -> Result<(), AppError> {
        if self
            .reports
            .repository()
            .remove_place(place_id, admin_id)
            .await?
        {
            Ok(())
        } else {
            Err(AppError::ResourceNotFound {
                resource: "Spot",
                id: i64::from(place_id),
            })
        }
    }

    /// A city or country sent as null cannot be found: Python names it None
    async fn locate(
        &self,
        city: Option<&str>,
        country: Option<&str>,
    ) -> Result<(f64, f64), AppError> {
        if let (Some(city), Some(country)) = (city, country) {
            if let Some(coordinates) = self.geocoder.locate(city, country).await {
                return Ok(coordinates);
            }
        } else {
            // geocoding.py strips both names and fails on None
            tracing::error!(
                "Unexpected error during geocoding for {}, {}: 'NoneType' object has no attribute 'strip'",
                city.unwrap_or("None"),
                country.unwrap_or("None")
            );
        }
        Err(AppError::InvalidInput(format!(
            "Could not find {}, {} on the map. Please check the city and country.",
            city.unwrap_or("None"),
            country.unwrap_or("None")
        )))
    }
}

/// Sent, and not the stored value
fn differs(change: &Option<Option<String>>, stored: &str) -> bool {
    change
        .as_ref()
        .is_some_and(|value| value.as_deref() != Some(stored))
}

/// The value sent, else the stored one
fn sent_or<'a>(change: &'a Option<Option<String>>, stored: &'a str) -> Option<&'a str> {
    match change {
        Some(value) => value.as_deref(),
        None => Some(stored),
    }
}
