//! Spots suggested and edited by members (create_place and update_place in
//! app/services/atlas_service.py). A new spot, or a published spot that changes, waits for an
//! admin: it is hidden from the map until its moderation request is approved.

use std::future::Future;

use vinylkeeper_domain::atlas::{Place, PlaceType, PublicPlace};
use vinylkeeper_domain::user::Member;

use crate::atlas::AtlasRepository;
use crate::error::AppError;
use crate::mail::{Mail, Mailer};

/// A spot as the member suggests it, already validated and trimmed like PlaceCreate
#[derive(Debug, Clone, PartialEq)]
pub struct NewSpot {
    pub name: String,
    pub address: String,
    pub city: String,
    pub country: String,
    pub latitude: Option<f64>,
    pub longitude: Option<f64>,
    pub description: Option<String>,
    pub source_url: Option<String>,
    /// i64: a valid int too large for the column must reach the lookup, which fails
    pub place_type_id: i64,
}

/// The fields of a PlaceUpdate. None: not sent. Some(None): sent as null, which is written as
/// NULL like `model_dump(exclude_unset=True)` does.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct SpotChanges {
    pub name: Option<Option<String>>,
    pub address: Option<Option<String>>,
    pub city: Option<Option<String>>,
    pub country: Option<Option<String>>,
    pub latitude: Option<Option<f64>>,
    pub longitude: Option<Option<f64>>,
    pub description: Option<Option<String>>,
    pub source_url: Option<Option<String>>,
    pub place_type_id: Option<Option<i64>>,
}

impl SpotChanges {
    /// The names of the fields sent, sorted, for the activity log
    pub fn sent(&self) -> Vec<&'static str> {
        let fields = [
            ("address", self.address.is_some()),
            ("city", self.city.is_some()),
            ("country", self.country.is_some()),
            ("description", self.description.is_some()),
            ("latitude", self.latitude.is_some()),
            ("longitude", self.longitude.is_some()),
            ("name", self.name.is_some()),
            ("place_type_id", self.place_type_id.is_some()),
            ("source_url", self.source_url.is_some()),
        ];
        fields
            .into_iter()
            .filter_map(|(name, sent)| sent.then_some(name))
            .collect()
    }

    /// Whether a value sent differs from the stored one, compared as stored (untrimmed)
    pub(crate) fn differ_from(&self, stored: &StoredSpot) -> bool {
        fn differs<T: PartialEq>(change: &Option<Option<T>>, current: Option<&T>) -> bool {
            change
                .as_ref()
                .is_some_and(|value| value.as_ref() != current)
        }
        let place = &stored.place;
        differs(&self.name, Some(&place.name))
            || differs(&self.address, Some(&place.address))
            || differs(&self.city, Some(&place.city))
            || differs(&self.country, Some(&place.country))
            || differs(&self.latitude, place.latitude.as_ref())
            || differs(&self.longitude, place.longitude.as_ref())
            || differs(&self.description, place.description.as_ref())
            || differs(&self.source_url, place.source_url.as_ref())
            || differs(&self.place_type_id, Some(&i64::from(place.place_type.id)))
    }
}

/// A valid spot with what decides who edits it and whether it is published
#[derive(Debug, Clone, PartialEq)]
pub struct StoredSpot {
    pub place: Place,
    pub submitted_by_id: Option<i32>,
    pub is_moderated: bool,
}

/// The values of a SpotChanges once the place type is known to exist. A place type sent as null
/// is written as NULL, which the column refuses: a bare 500, as in the Python backend.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct SpotUpdate {
    pub changes: SpotChanges,
    pub place_type_id: Option<Option<i32>>,
}

pub trait SpotRepository: Send + Sync {
    fn place_type(
        &self,
        id: i32,
    ) -> impl Future<Output = Result<Option<PlaceType>, AppError>> + Send;

    /// The spot, unpublished, and its pending moderation request, in one transaction
    fn create_spot(
        &self,
        member_id: i32,
        spot: &NewSpot,
        place_type_id: i32,
        coordinates: (f64, f64),
    ) -> impl Future<Output = Result<Place, AppError>> + Send;

    /// A valid spot, published or not
    fn stored_spot(
        &self,
        id: i32,
    ) -> impl Future<Output = Result<Option<StoredSpot>, AppError>> + Send;

    /// Writes the fields sent and updated_at. With `moderation_by`, the spot is unpublished and
    /// a pending moderation request is opened in the same transaction.
    fn update_spot(
        &self,
        id: i32,
        update: &SpotUpdate,
        moderation_by: Option<i32>,
    ) -> impl Future<Output = Result<(), AppError>> + Send;
}

/// Coordinates of a city, by its name and country. None when it is not found or the service
/// fails: the member is asked to check what they typed.
pub trait Geocoder: Send + Sync {
    fn locate(&self, city: &str, country: &str) -> impl Future<Output = Option<(f64, f64)>> + Send;
}

/// What the admin mail says about a spot waiting for them
#[derive(Debug, Clone, PartialEq)]
pub struct Suggestion {
    pub place_id: i32,
    pub place_name: String,
    pub city: String,
    pub country: String,
    pub place_type: String,
    pub description: Option<String>,
    pub username: String,
    pub user_email: String,
}

impl Suggestion {
    fn new(place: &Place, member: &Member) -> Self {
        Self {
            place_id: place.id,
            place_name: place.name.clone(),
            city: place.city.clone(),
            country: place.country.clone(),
            place_type: place.place_type.name.clone(),
            description: place.description.clone(),
            username: member.username.clone(),
            user_email: member.email.clone(),
        }
    }
}

pub struct SpotService<R, G, M> {
    repository: R,
    geocoder: G,
    mailer: M,
    /// EMAIL_ADMIN, told of every spot to moderate
    admin_email: String,
}

impl<R, G, M> SpotService<R, G, M>
where
    R: SpotRepository + AtlasRepository,
    G: Geocoder,
    M: Mailer,
{
    pub fn new(repository: R, geocoder: G, mailer: M, admin_email: String) -> Self {
        Self {
            repository,
            geocoder,
            mailer,
            admin_email,
        }
    }

    /// The spot as the public will see it once approved, and the mail for the admin. Without
    /// both coordinates, those of the city are looked up.
    pub async fn create(
        &self,
        member: &Member,
        spot: &NewSpot,
    ) -> Result<(PublicPlace, Suggestion), AppError> {
        if spot.latitude.is_some() != spot.longitude.is_some() {
            return Err(AppError::InvalidRequest(
                "Both latitude and longitude are required".to_owned(),
            ));
        }
        let place_type_id = self.existing_place_type(spot.place_type_id).await?;
        let coordinates = match (spot.latitude, spot.longitude) {
            (Some(latitude), Some(longitude)) => (latitude, longitude),
            _ => self.locate(&spot.city, &spot.country).await?,
        };
        let place = self
            .repository
            .create_spot(member.id, spot, place_type_id, coordinates)
            .await?;
        let suggestion = Suggestion::new(&place, member);
        Ok((public(place, 0, false)?, suggestion))
    }

    /// Only the member who suggested a spot edits it. A published spot whose content changes
    /// goes back to moderation, or the approval would cover anything: the mail for the admin is
    /// returned then.
    pub async fn update(
        &self,
        member: &Member,
        place_id: i32,
        changes: SpotChanges,
    ) -> Result<(PublicPlace, Option<Suggestion>), AppError> {
        let stored = self.stored_spot(place_id).await?;
        if stored.submitted_by_id != Some(member.id) {
            return Err(AppError::Forbidden(
                "You don't have permission to update this spot",
            ));
        }
        let place_type_id = match changes.place_type_id {
            None => None,
            Some(None) => {
                return Err(AppError::InvalidRequest(
                    "Spot type with ID None not found".to_owned(),
                ));
            }
            Some(Some(id)) => Some(Some(self.existing_place_type(id).await?)),
        };
        let changed = changes.differ_from(&stored);
        let back_to_moderation = changed && stored.is_moderated;
        // SQLAlchemy writes nothing when no value changes: updated_at is kept
        if changed {
            let update = SpotUpdate {
                changes,
                place_type_id,
            };
            let moderation_by = back_to_moderation.then_some(member.id);
            self.repository
                .update_spot(place_id, &update, moderation_by)
                .await?;
        }
        let updated = self.stored_spot(place_id).await?.place;
        let likes = self
            .repository
            .likes(Some(member.id), &[place_id])
            .await?
            .remove(&place_id)
            .unwrap_or_default();
        let suggestion = back_to_moderation.then(|| Suggestion::new(&updated, member));
        Ok((
            public(updated, likes.count, likes.liked_by_viewer)?,
            suggestion,
        ))
    }

    /// Never fails: the spot is saved and the response gone
    pub async fn notify_admin(&self, suggestion: &Suggestion) {
        let mail = Mail::NewAtlasSpot {
            place_name: &suggestion.place_name,
            city: &suggestion.city,
            country: &suggestion.country,
            place_type: &suggestion.place_type,
            username: &suggestion.username,
            user_email: &suggestion.user_email,
            description: suggestion.description.as_deref(),
        };
        if !self.mailer.send(&self.admin_email, mail).await {
            tracing::warn!(
                "New place suggestion email could not be sent for place_id={}",
                suggestion.place_id
            );
        }
    }

    async fn stored_spot(&self, place_id: i32) -> Result<StoredSpot, AppError> {
        self.repository
            .stored_spot(place_id)
            .await?
            .ok_or(AppError::ResourceNotFound {
                resource: "Spot",
                id: i64::from(place_id),
            })
    }

    async fn existing_place_type(&self, id: i64) -> Result<i32, AppError> {
        place_type_column(&self.repository, id)
            .await?
            .ok_or_else(|| AppError::InvalidRequest(format!("Spot type with ID {id} not found")))
    }

    /// A city that does not exist is a wrong entry of the member, not a failure of the service
    async fn locate(&self, city: &str, country: &str) -> Result<(f64, f64), AppError> {
        if let Some(coordinates) = self.geocoder.locate(city, country).await {
            return Ok(coordinates);
        }
        tracing::warn!(
            "Failed to geocode {city}, {country}. Cannot create place without valid coordinates."
        );
        Err(AppError::InvalidRequest(format!(
            "Could not find coordinates for {city}, {country}. Please check the city and country names."
        )))
    }
}

/// The id of an existing place type, None when there is none. An id beyond the integer column
/// fails like the query of the Python backend: a bare 500.
pub(crate) async fn place_type_column<R: SpotRepository>(
    repository: &R,
    id: i64,
) -> Result<Option<i32>, AppError> {
    let Ok(column_id) = i32::try_from(id) else {
        return Err(AppError::unexpected(OutOfRange(id)));
    };
    Ok(repository.place_type(column_id).await?.map(|_| column_id))
}

/// The response schema refuses a spot it cannot show: a 500 in the Python backend
fn public(place: Place, likes_count: i64, is_liked: bool) -> Result<PublicPlace, AppError> {
    PublicPlace::new(place, likes_count, is_liked).map_err(|rejected| {
        AppError::unexpected(std::io::Error::other(format!(
            "response validation failed: {rejected}"
        )))
    })
}

#[derive(Debug, thiserror::Error)]
#[error("value out of int32 range: {0}")]
struct OutOfRange(i64);
