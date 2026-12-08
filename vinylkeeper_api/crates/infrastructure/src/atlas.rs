//! The Atlas tables, read with the same SQL as app/repositories/atlas_repository.py. The queries
//! without ORDER BY keep none, so rows come in the order PostgreSQL gives, as for Python.

use std::collections::HashMap;

use sqlx::{FromRow, PgPool, Postgres, QueryBuilder, Transaction};
use time::OffsetDateTime;
use vinylkeeper_application::atlas::{AtlasRepository, PlaceLikes};
use vinylkeeper_application::error::AppError;
use vinylkeeper_application::spots::{NewSpot, SpotRepository, SpotUpdate, StoredSpot};
use vinylkeeper_domain::atlas::{MapPlace, Place, PlaceType};

#[derive(Clone)]
pub struct PgAtlasRepository {
    pool: PgPool,
}

impl PgAtlasRepository {
    pub fn new(pool: PgPool) -> Self {
        Self { pool }
    }
}

#[derive(FromRow)]
struct MapPlaceRow {
    id: i32,
    latitude: f64,
    longitude: f64,
    city: String,
    country: String,
    name: String,
    place_type: String,
}

#[derive(FromRow)]
struct PlaceRow {
    id: i32,
    name: String,
    address: String,
    city: String,
    country: String,
    latitude: Option<f64>,
    longitude: Option<f64>,
    description: Option<String>,
    source_url: Option<String>,
    place_type_id: i32,
    created_at: OffsetDateTime,
    updated_at: OffsetDateTime,
}

#[derive(FromRow)]
struct PlaceTypeRow {
    id: i32,
    name: String,
}

#[derive(FromRow)]
struct LikesRow {
    place_id: i32,
    count: i64,
    is_liked: i32,
}

impl From<PlaceTypeRow> for PlaceType {
    fn from(row: PlaceTypeRow) -> Self {
        Self {
            id: row.id,
            name: row.name,
        }
    }
}

impl AtlasRepository for PgAtlasRepository {
    async fn map_places(&self) -> Result<Vec<MapPlace>, AppError> {
        let rows: Vec<MapPlaceRow> = sqlx::query_as(
            "SELECT places.id, places.latitude, places.longitude, places.city, places.country, \
                places.name, place_types.name AS place_type \
             FROM places JOIN place_types ON place_types.id = places.place_type_id \
             WHERE places.is_valid IS true AND places.is_moderated IS true \
                AND places.latitude IS NOT NULL AND places.longitude IS NOT NULL",
        )
        .fetch_all(&self.pool)
        .await
        .map_err(AppError::unexpected)?;
        Ok(rows
            .into_iter()
            .map(|row| MapPlace {
                id: row.id,
                latitude: row.latitude,
                longitude: row.longitude,
                city: row.city,
                country: row.country,
                name: row.name,
                place_type: row.place_type,
            })
            .collect())
    }

    async fn places_by_location(&self, country: &str, city: &str) -> Result<Vec<Place>, AppError> {
        // Two queries like SQLAlchemy's selectinload, so the sort of the spots is the same
        let rows: Vec<PlaceRow> = sqlx::query_as(
            "SELECT id, name, address, city, country, latitude, longitude, description, \
                source_url, place_type_id, created_at, updated_at \
             FROM places \
             WHERE is_valid IS true AND is_moderated IS true AND country = $1 AND city = $2 \
             ORDER BY name",
        )
        .bind(country)
        .bind(city)
        .fetch_all(&self.pool)
        .await
        .map_err(AppError::unexpected)?;
        if rows.is_empty() {
            return Ok(Vec::new());
        }

        let type_ids: Vec<i32> = rows.iter().map(|row| row.place_type_id).collect();
        let types: HashMap<i32, PlaceType> = sqlx::query_as::<_, PlaceTypeRow>(
            "SELECT id, name FROM place_types WHERE id = ANY($1)",
        )
        .bind(&type_ids)
        .fetch_all(&self.pool)
        .await
        .map_err(AppError::unexpected)?
        .into_iter()
        .map(|row| (row.id, PlaceType::from(row)))
        .collect();

        let mut places = Vec::with_capacity(rows.len());
        for row in rows {
            // The foreign key guarantees the type exists
            let Some(place_type) = types.get(&row.place_type_id).cloned() else {
                continue;
            };
            places.push(Place {
                id: row.id,
                name: row.name,
                address: row.address,
                city: row.city,
                country: row.country,
                latitude: row.latitude,
                longitude: row.longitude,
                description: row.description,
                source_url: row.source_url,
                place_type,
                created_at: row.created_at,
                updated_at: row.updated_at,
            });
        }
        Ok(places)
    }

    async fn likes(
        &self,
        viewer_id: Option<i32>,
        place_ids: &[i32],
    ) -> Result<HashMap<i32, PlaceLikes>, AppError> {
        let rows: Vec<LikesRow> = sqlx::query_as(
            "SELECT place_id, count(id) AS count, \
                max(CASE WHEN user_id = $1 THEN 1 ELSE 0 END) AS is_liked \
             FROM place_likes WHERE place_id = ANY($2) GROUP BY place_id",
        )
        .bind(viewer_id)
        .bind(place_ids)
        .fetch_all(&self.pool)
        .await
        .map_err(AppError::unexpected)?;
        Ok(rows
            .into_iter()
            .map(|row| {
                let likes = PlaceLikes {
                    count: row.count,
                    liked_by_viewer: row.is_liked == 1,
                };
                (row.place_id, likes)
            })
            .collect())
    }

    async fn place_types(&self) -> Result<Vec<PlaceType>, AppError> {
        let rows: Vec<PlaceTypeRow> = sqlx::query_as("SELECT id, name FROM place_types")
            .fetch_all(&self.pool)
            .await
            .map_err(AppError::unexpected)?;
        Ok(rows.into_iter().map(PlaceType::from).collect())
    }

    async fn moderated_place_name(&self, place_id: i32) -> Result<Option<String>, AppError> {
        sqlx::query_scalar(
            "SELECT name FROM places WHERE id = $1 AND is_valid IS true AND is_moderated IS true",
        )
        .bind(place_id)
        .fetch_optional(&self.pool)
        .await
        .map_err(AppError::unexpected)
    }

    async fn add_like(&self, member_id: i32, place_id: i32) -> Result<bool, AppError> {
        let result = sqlx::query(
            "INSERT INTO place_likes (user_id, place_id) VALUES ($1, $2) \
             ON CONFLICT ON CONSTRAINT uq_user_place_like DO NOTHING",
        )
        .bind(member_id)
        .bind(place_id)
        .execute(&self.pool)
        .await
        .map_err(AppError::unexpected)?;
        Ok(result.rows_affected() == 1)
    }

    async fn remove_like(&self, member_id: i32, place_id: i32) -> Result<bool, AppError> {
        let result = sqlx::query("DELETE FROM place_likes WHERE user_id = $1 AND place_id = $2")
            .bind(member_id)
            .bind(place_id)
            .execute(&self.pool)
            .await
            .map_err(AppError::unexpected)?;
        Ok(result.rows_affected() > 0)
    }
}

/// A spot with its type, and what decides who edits it and whether it is published
#[derive(FromRow)]
struct SpotRow {
    id: i32,
    name: String,
    address: String,
    city: String,
    country: String,
    latitude: Option<f64>,
    longitude: Option<f64>,
    description: Option<String>,
    source_url: Option<String>,
    place_type_id: i32,
    place_type_name: String,
    submitted_by_id: Option<i32>,
    is_moderated: bool,
    created_at: OffsetDateTime,
    updated_at: OffsetDateTime,
}

impl From<SpotRow> for StoredSpot {
    fn from(row: SpotRow) -> Self {
        Self {
            place: Place {
                id: row.id,
                name: row.name,
                address: row.address,
                city: row.city,
                country: row.country,
                latitude: row.latitude,
                longitude: row.longitude,
                description: row.description,
                source_url: row.source_url,
                place_type: PlaceType {
                    id: row.place_type_id,
                    name: row.place_type_name,
                },
                created_at: row.created_at,
                updated_at: row.updated_at,
            },
            submitted_by_id: row.submitted_by_id,
            is_moderated: row.is_moderated,
        }
    }
}

/// The query of a SpotRow with the given condition, as a literal: SQLx refuses SQL built at run
/// time, which could carry an injection
macro_rules! spot_query {
    ($condition:literal) => {
        concat!(
            "SELECT places.id, places.name, places.address, places.city, places.country, ",
            "places.latitude, places.longitude, places.description, places.source_url, ",
            "places.place_type_id, place_types.name AS place_type_name, places.submitted_by_id, ",
            "places.is_moderated, places.created_at, places.updated_at ",
            "FROM places JOIN place_types ON place_types.id = places.place_type_id WHERE ",
            $condition
        )
    };
}

/// The pending moderation request of a spot, inside the transaction that changes the spot
async fn open_moderation_request(
    tx: &mut Transaction<'_, Postgres>,
    place_id: i32,
    member_id: i32,
) -> Result<(), AppError> {
    let pending: Option<i32> =
        sqlx::query_scalar("SELECT id FROM moderation_statuses WHERE name = 'pending'")
            .fetch_optional(&mut **tx)
            .await
            .map_err(AppError::unexpected)?;
    let status_id = pending.ok_or(AppError::PendingStatusMissing)?;
    sqlx::query(
        "INSERT INTO moderation_requests (place_id, user_id, status_id) VALUES ($1, $2, $3)",
    )
    .bind(place_id)
    .bind(member_id)
    .bind(status_id)
    .execute(&mut **tx)
    .await
    .map_err(AppError::unexpected)?;
    Ok(())
}

impl SpotRepository for PgAtlasRepository {
    async fn place_type(&self, id: i32) -> Result<Option<PlaceType>, AppError> {
        let row: Option<PlaceTypeRow> =
            sqlx::query_as("SELECT id, name FROM place_types WHERE id = $1")
                .bind(id)
                .fetch_optional(&self.pool)
                .await
                .map_err(AppError::unexpected)?;
        Ok(row.map(PlaceType::from))
    }

    async fn create_spot(
        &self,
        member_id: i32,
        spot: &NewSpot,
        place_type_id: i32,
        (latitude, longitude): (f64, f64),
    ) -> Result<Place, AppError> {
        let mut tx = self.pool.begin().await.map_err(AppError::unexpected)?;
        let id: i32 = sqlx::query_scalar(
            "INSERT INTO places (name, address, city, country, latitude, longitude, description, \
                source_url, place_type_id, submitted_by_id, is_moderated, is_valid) \
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, false, true) RETURNING id",
        )
        .bind(&spot.name)
        .bind(&spot.address)
        .bind(&spot.city)
        .bind(&spot.country)
        .bind(latitude)
        .bind(longitude)
        .bind(&spot.description)
        .bind(&spot.source_url)
        .bind(place_type_id)
        .bind(member_id)
        .fetch_one(&mut *tx)
        .await
        .map_err(AppError::unexpected)?;
        open_moderation_request(&mut tx, id, member_id).await?;
        tx.commit().await.map_err(AppError::unexpected)?;

        let row: SpotRow = sqlx::query_as(spot_query!("places.id = $1"))
            .bind(id)
            .fetch_one(&self.pool)
            .await
            .map_err(AppError::unexpected)?;
        Ok(StoredSpot::from(row).place)
    }

    async fn stored_spot(&self, id: i32) -> Result<Option<StoredSpot>, AppError> {
        let row: Option<SpotRow> =
            sqlx::query_as(spot_query!("places.id = $1 AND places.is_valid IS true"))
                .bind(id)
                .fetch_optional(&self.pool)
                .await
                .map_err(AppError::unexpected)?;
        Ok(row.map(StoredSpot::from))
    }

    async fn update_spot(
        &self,
        id: i32,
        update: &SpotUpdate,
        moderation_by: Option<i32>,
    ) -> Result<(), AppError> {
        let changes = &update.changes;
        let mut query = QueryBuilder::<Postgres>::new("UPDATE places SET ");
        let mut columns = query.separated(", ");
        // Column names are fixed here, only the values are bound
        let texts = [
            ("name", &changes.name),
            ("address", &changes.address),
            ("city", &changes.city),
            ("country", &changes.country),
            ("description", &changes.description),
            ("source_url", &changes.source_url),
        ];
        for (column, change) in texts {
            if let Some(value) = change {
                columns.push(format!("{column} = "));
                columns.push_bind_unseparated(value.clone());
            }
        }
        for (column, change) in [
            ("latitude", changes.latitude),
            ("longitude", changes.longitude),
        ] {
            if let Some(value) = change {
                columns.push(format!("{column} = "));
                columns.push_bind_unseparated(value);
            }
        }
        if let Some(place_type_id) = update.place_type_id {
            columns.push("place_type_id = ");
            columns.push_bind_unseparated(place_type_id);
        }
        if moderation_by.is_some() {
            columns.push("is_moderated = false");
        }
        // onupdate=func.now() of the model
        columns.push("updated_at = now()");
        query.push(" WHERE id = ");
        query.push_bind(id);

        let mut tx = self.pool.begin().await.map_err(AppError::unexpected)?;
        query
            .build()
            .execute(&mut *tx)
            .await
            .map_err(AppError::unexpected)?;
        if let Some(member_id) = moderation_by {
            open_moderation_request(&mut tx, id, member_id).await?;
        }
        tx.commit().await.map_err(AppError::unexpected)
    }
}
