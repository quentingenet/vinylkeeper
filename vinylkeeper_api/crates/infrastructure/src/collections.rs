//! The collections tables, read with the queries of app/repositories/collection_repository.py
//! and like_repository.py. The owner is always there: a collection goes with its account.

use std::collections::HashMap;

use sqlx::{FromRow, PgPool};
use time::OffsetDateTime;
use vinylkeeper_application::collections::{
    AddedOrder, CollectionHead, CollectionRepository, Likes, ListedCollection, PublicOrder,
    SearchResults, SearchScope, Visibility,
};
use vinylkeeper_application::error::AppError;
use vinylkeeper_domain::collections::{CollectionDetails, Owner, SharedCollection};
use vinylkeeper_domain::records::{
    AlbumCopy, CollectionArtist, ExternalSource, Pressing, VinylState,
};

use crate::blocks::visible_member;
use crate::works::{a_to_z, album_part, artist_part, work_key};

#[derive(Clone)]
pub struct PgCollectionRepository {
    pool: PgPool,
}

impl PgCollectionRepository {
    pub fn new(pool: PgPool) -> Self {
        Self { pool }
    }
}

/// Owner, name and creation of a collection
pub(crate) async fn head(pool: &PgPool, id: i32) -> Result<Option<CollectionHead>, AppError> {
    let row: Option<(i32, String, OffsetDateTime)> =
        sqlx::query_as("SELECT owner_id, name, created_at FROM collections WHERE id = $1")
            .bind(id)
            .fetch_optional(pool)
            .await
            .map_err(AppError::unexpected)?;
    Ok(row.map(|(owner_id, name, created_at)| CollectionHead {
        owner_id,
        name,
        created_at,
    }))
}

#[derive(FromRow)]
struct DetailsRow {
    id: i32,
    name: String,
    description: Option<String>,
    is_public: bool,
    share_token: String,
    mood_id: Option<i32>,
    owner_id: i32,
    username: String,
    user_uuid: String,
    likes_count: i64,
    is_liked: bool,
    created_at: OffsetDateTime,
    updated_at: OffsetDateTime,
}

impl From<DetailsRow> for CollectionDetails {
    fn from(row: DetailsRow) -> Self {
        Self {
            id: row.id,
            name: row.name,
            description: row.description,
            is_public: row.is_public,
            share_token: row.share_token,
            mood_id: row.mood_id,
            owner_id: row.owner_id,
            owner: Owner {
                username: row.username,
                user_uuid: row.user_uuid,
            },
            likes_count: row.likes_count,
            is_liked: row.is_liked,
            created_at: row.created_at,
            updated_at: row.updated_at,
        }
    }
}

#[derive(FromRow)]
struct ListedRow {
    id: i32,
    name: String,
    description: Option<String>,
    is_public: bool,
    share_token: String,
    mood_id: Option<i32>,
    username: String,
    user_uuid: String,
    albums_count: i64,
    artists_count: i64,
    created_at: OffsetDateTime,
    updated_at: OffsetDateTime,
    saved_from_collection_id: Option<i32>,
}

impl From<ListedRow> for ListedCollection {
    fn from(row: ListedRow) -> Self {
        Self {
            id: row.id,
            name: row.name,
            description: row.description,
            is_public: row.is_public,
            share_token: row.share_token,
            mood_id: row.mood_id,
            owner: Owner {
                username: row.username,
                user_uuid: row.user_uuid,
            },
            albums_count: row.albums_count,
            artists_count: row.artists_count,
            created_at: row.created_at,
            updated_at: row.updated_at,
            saved_from_collection_id: row.saved_from_collection_id,
        }
    }
}

#[derive(FromRow)]
struct PressingRow {
    work: String,
    id: i32,
    external_album_id: String,
    external_source_id: i32,
    external_source_name: String,
    title: Option<String>,
    image_url: Option<String>,
    created_at: OffsetDateTime,
    updated_at: OffsetDateTime,
    external_master_id: Option<String>,
    pressing_confirmed: bool,
    release_year: Option<i16>,
    country: Option<String>,
    label: Option<String>,
    catno: Option<String>,
    formats: Option<Vec<String>>,
}

#[derive(FromRow)]
struct CopyRow {
    album_id: i32,
    id: i32,
    state_record: Option<i32>,
    state_cover: Option<i32>,
    acquisition_month_year: Option<String>,
    created_at: OffsetDateTime,
    updated_at: OffsetDateTime,
}

impl From<CopyRow> for AlbumCopy {
    fn from(row: CopyRow) -> Self {
        Self {
            id: row.id,
            state_record: row.state_record.and_then(VinylState::from_id),
            state_cover: row.state_cover.and_then(VinylState::from_id),
            acquisition_month_year: row.acquisition_month_year,
            created_at: row.created_at,
            updated_at: row.updated_at,
        }
    }
}

#[derive(FromRow)]
struct ArtistRow {
    id: i32,
    external_artist_id: String,
    title: Option<String>,
    image_url: Option<String>,
    external_source_id: i32,
    external_source_name: String,
    created_at: OffsetDateTime,
    updated_at: OffsetDateTime,
}

impl From<ArtistRow> for CollectionArtist {
    fn from(row: ArtistRow) -> Self {
        Self {
            id: row.id,
            external_artist_id: row.external_artist_id,
            title: row.title,
            image_url: row.image_url,
            external_source: ExternalSource {
                id: row.external_source_id,
                name: row.external_source_name,
            },
            created_at: row.created_at,
            updated_at: row.updated_at,
        }
    }
}

/// The works of a collection with their first and last addition
macro_rules! works {
    () => {
        concat!(
            "SELECT ",
            work_key!(),
            " AS work, min(ca.created_at) AS first_added, max(ca.created_at) AS last_added ",
            "FROM collection_album ca JOIN albums a ON a.id = ca.album_id ",
            "WHERE ca.collection_id = $1 GROUP BY 1"
        )
    };
}

/// The works of a collection with the title of their card, that of the first pressing added (the
/// order of `pressings`), followed by the given clauses, as a literal
macro_rules! titled_works {
    ($($clauses:expr),+) => {
        concat!(
            "SELECT work FROM (SELECT ",
            work_key!(),
            " AS work, (array_agg(nullif(a.title, '') ",
            "ORDER BY ca.created_at ASC NULLS FIRST, a.id))[1] AS title ",
            "FROM collection_album ca JOIN albums a ON a.id = ca.album_id ",
            "WHERE ca.collection_id = $1 GROUP BY 1) g ",
            $($clauses),+
        )
    };
}

/// The pressings of a collection (a PressingRow) followed by the given clauses, as a literal.
/// The dates are those of the addition, or the album's own when the row has none.
macro_rules! pressing_query {
    ($($clauses:expr),+) => {
        concat!(
            "SELECT ",
            work_key!(),
            " AS work, a.id, a.external_album_id, a.external_source_id, ",
            "es.name AS external_source_name, a.title, a.image_url, ",
            "coalesce(ca.created_at, a.created_at) AS created_at, ",
            "coalesce(ca.updated_at, a.updated_at) AS updated_at, ",
            "a.external_master_id, ca.pressing_confirmed, a.release_year, a.country, a.label, ",
            "a.catno, a.formats::text[] AS formats ",
            "FROM albums a JOIN collection_album ca ON ca.album_id = a.id ",
            "JOIN external_sources es ON es.id = a.external_source_id ",
            "WHERE ca.collection_id = $1 AND ",
            $($clauses),+
        )
    };
}

/// The artists of a collection (an ArtistRow) followed by the given clauses, as a literal
macro_rules! artist_query {
    ($dates:expr, $($clauses:expr),+) => {
        concat!(
            "SELECT ar.id, ar.external_artist_id, ar.title, ar.image_url, ar.external_source_id, ",
            "es.name AS external_source_name, ",
            $dates,
            " FROM artists ar JOIN collection_artist cr ON cr.artist_id = ar.id ",
            "JOIN external_sources es ON es.id = ar.external_source_id ",
            "WHERE cr.collection_id = $1 ",
            $($clauses),+
        )
    };
}

/// The dates of the addition, or the artist's own when the row has none
macro_rules! added_dates {
    () => {
        "coalesce(cr.created_at, ar.created_at) AS created_at, \
         coalesce(cr.updated_at, ar.updated_at) AS updated_at"
    };
}

/// A list of collections with their counts, followed by the given clauses, as a literal: SQLx
/// refuses SQL built at run time. The albums are counted by work (work_queries.py): the pressings
/// of one Discogs master, or a release without master, alone.
macro_rules! listed_query {
    ($($clauses:expr),+) => {
        concat!(
            "SELECT c.id, c.name, c.description, c.is_public, c.share_token, c.mood_id, ",
            "u.username, u.user_uuid::text AS user_uuid, ",
            "(SELECT count(DISTINCT ",
            work_key!(),
            ") ",
            "FROM collection_album ca JOIN albums a ON a.id = ca.album_id ",
            "WHERE ca.collection_id = c.id) AS albums_count, ",
            "(SELECT count(cr.artist_id) FROM collection_artist cr ",
            "WHERE cr.collection_id = c.id) AS artists_count, ",
            "c.created_at, c.updated_at, c.saved_from_collection_id ",
            "FROM collections c JOIN users u ON u.id = c.owner_id ",
            $($clauses),+
        )
    };
}

/// The public collections of the other members that hold something, none of a member blocked
/// either way or disabled
macro_rules! public_filter {
    () => {
        concat!(
            "c.is_public IS true AND c.owner_id <> $1 AND ",
            visible_member!("$1", "c.owner_id"),
            "AND (",
            "EXISTS (SELECT 1 FROM collection_album ca WHERE ca.collection_id = c.id) OR ",
            "EXISTS (SELECT 1 FROM collection_artist cr WHERE cr.collection_id = c.id)) "
        )
    };
}

impl CollectionRepository for PgCollectionRepository {
    async fn details(
        &self,
        id: i32,
        viewer_id: i32,
    ) -> Result<Option<CollectionDetails>, AppError> {
        let row: Option<DetailsRow> = sqlx::query_as(
            "SELECT c.id, c.name, c.description, c.is_public, c.share_token, c.mood_id, \
                c.owner_id, u.username, u.user_uuid::text AS user_uuid, \
                (SELECT count(*) FROM likes l WHERE l.collection_id = c.id) AS likes_count, \
                EXISTS (SELECT 1 FROM likes l WHERE l.collection_id = c.id AND l.user_id = $2) \
                    AS is_liked, \
                c.created_at, c.updated_at \
             FROM collections c JOIN users u ON u.id = c.owner_id WHERE c.id = $1",
        )
        .bind(id)
        .bind(viewer_id)
        .fetch_optional(&self.pool)
        .await
        .map_err(AppError::unexpected)?;
        Ok(row.map(CollectionDetails::from))
    }

    async fn member_collections(
        &self,
        owner_id: i32,
        limit: i64,
        offset: i64,
    ) -> Result<Vec<ListedCollection>, AppError> {
        let rows: Vec<ListedRow> = sqlx::query_as(listed_query!(
            "WHERE c.owner_id = $1 ORDER BY c.created_at DESC LIMIT $2 OFFSET $3"
        ))
        .bind(owner_id)
        .bind(limit)
        .bind(offset)
        .fetch_all(&self.pool)
        .await
        .map_err(AppError::unexpected)?;
        Ok(rows.into_iter().map(ListedCollection::from).collect())
    }

    async fn count_member_collections(&self, owner_id: i32) -> Result<i64, AppError> {
        sqlx::query_scalar("SELECT count(*) FROM collections WHERE owner_id = $1")
            .bind(owner_id)
            .fetch_one(&self.pool)
            .await
            .map_err(AppError::unexpected)
    }

    async fn public_collections(
        &self,
        viewer_id: i32,
        order: PublicOrder,
        limit: i64,
        offset: i64,
    ) -> Result<Vec<ListedCollection>, AppError> {
        let sql = match order {
            PublicOrder::UpdatedAt => listed_query!(
                "WHERE ",
                public_filter!(),
                "ORDER BY c.updated_at DESC LIMIT $2 OFFSET $3"
            ),
            PublicOrder::CreatedAt => listed_query!(
                "WHERE ",
                public_filter!(),
                "ORDER BY c.created_at DESC LIMIT $2 OFFSET $3"
            ),
            PublicOrder::LikesCount => listed_query!(
                "LEFT JOIN likes l ON l.collection_id = c.id WHERE ",
                public_filter!(),
                "GROUP BY c.id, u.id ORDER BY count(l.id) DESC, c.created_at DESC, c.id DESC \
                 LIMIT $2 OFFSET $3"
            ),
        };
        let rows: Vec<ListedRow> = sqlx::query_as(sql)
            .bind(viewer_id)
            .bind(limit)
            .bind(offset)
            .fetch_all(&self.pool)
            .await
            .map_err(AppError::unexpected)?;
        Ok(rows.into_iter().map(ListedCollection::from).collect())
    }

    async fn count_public_collections(&self, viewer_id: i32) -> Result<i64, AppError> {
        sqlx::query_scalar(concat!(
            "SELECT count(*) FROM collections c WHERE ",
            public_filter!()
        ))
        .bind(viewer_id)
        .fetch_one(&self.pool)
        .await
        .map_err(AppError::unexpected)
    }

    async fn likes(
        &self,
        viewer_id: i32,
        collection_ids: &[i32],
    ) -> Result<HashMap<i32, Likes>, AppError> {
        let rows: Vec<(i32, i64, bool)> = sqlx::query_as(
            "SELECT collection_id, count(id), bool_or(user_id = $1) FROM likes \
             WHERE collection_id = ANY($2) GROUP BY collection_id",
        )
        .bind(viewer_id)
        .bind(collection_ids)
        .fetch_all(&self.pool)
        .await
        .map_err(AppError::unexpected)?;
        Ok(rows
            .into_iter()
            .map(|(id, count, liked_by_viewer)| {
                (
                    id,
                    Likes {
                        count,
                        liked_by_viewer,
                    },
                )
            })
            .collect())
    }

    async fn preview_images(
        &self,
        collection_ids: &[i32],
        limit: i64,
    ) -> Result<HashMap<i32, Vec<String>>, AppError> {
        // The draw follows md5 of the album id and the date: stable within a day, so refetching
        // a list does not reshuffle the mosaics. The date is that of the session time zone.
        // Only covers of the Discogs image CDN, the only ones the proxy serves: an album may keep
        // the blank placeholder of Discogs (st.discogs.com/.../spacer.gif) as its image, and a
        // single cover the mosaic cannot show made the whole collection fall back to the default.
        let rows: Vec<(i32, String)> = sqlx::query_as(
            "SELECT collection_id, image_url FROM ( \
                SELECT collection_id, image_url, row_number() OVER ( \
                    PARTITION BY collection_id \
                    ORDER BY md5(concat(album_id, ':', current_date))) AS position \
                FROM ( \
                    SELECT DISTINCT ON (ca.collection_id, \
                        coalesce(a.external_master_id, 'release:' || a.id::text)) \
                        ca.collection_id, ca.album_id, a.image_url \
                    FROM collection_album ca JOIN albums a ON a.id = ca.album_id \
                    WHERE ca.collection_id = ANY($1) \
                        AND a.image_url LIKE 'https://i.discogs.com/%' \
                    ORDER BY ca.collection_id, \
                        coalesce(a.external_master_id, 'release:' || a.id::text), ca.album_id \
                ) covers \
             ) ranked \
             WHERE position <= $2 ORDER BY collection_id, position",
        )
        .bind(collection_ids)
        .bind(limit)
        .fetch_all(&self.pool)
        .await
        .map_err(AppError::unexpected)?;
        let mut previews: HashMap<i32, Vec<String>> = HashMap::new();
        for (collection_id, image_url) in rows {
            previews.entry(collection_id).or_default().push(image_url);
        }
        Ok(previews)
    }

    async fn shared(&self, share_token: &str) -> Result<Option<SharedCollection>, AppError> {
        let row: Option<(i32, String, Option<String>, bool, i32, String)> = sqlx::query_as(
            "SELECT c.id, c.name, c.description, c.is_public, c.owner_id, u.username \
             FROM collections c JOIN users u ON u.id = c.owner_id \
             WHERE c.share_token = $1 AND u.is_active",
        )
        .bind(share_token)
        .fetch_optional(&self.pool)
        .await
        .map_err(AppError::unexpected)?;
        Ok(row.map(
            |(id, name, description, is_public, owner_id, owner_username)| SharedCollection {
                id,
                name,
                description,
                is_public,
                owner_id,
                owner_username,
            },
        ))
    }

    async fn likes_count(&self, collection_id: i32) -> Result<i64, AppError> {
        sqlx::query_scalar("SELECT count(id) FROM likes WHERE collection_id = $1")
            .bind(collection_id)
            .fetch_one(&self.pool)
            .await
            .map_err(AppError::unexpected)
    }

    async fn add_like(&self, member_id: i32, collection_id: i32) -> Result<bool, AppError> {
        let result = sqlx::query(
            "INSERT INTO likes (user_id, collection_id) VALUES ($1, $2) \
             ON CONFLICT ON CONSTRAINT uq_user_collection_like DO NOTHING",
        )
        .bind(member_id)
        .bind(collection_id)
        .execute(&self.pool)
        .await
        .map_err(AppError::unexpected)?;
        Ok(result.rows_affected() == 1)
    }

    async fn remove_like(&self, member_id: i32, collection_id: i32) -> Result<bool, AppError> {
        let result = sqlx::query("DELETE FROM likes WHERE user_id = $1 AND collection_id = $2")
            .bind(member_id)
            .bind(collection_id)
            .execute(&self.pool)
            .await
            .map_err(AppError::unexpected)?;
        Ok(result.rows_affected() > 0)
    }

    async fn saves_of(
        &self,
        collection_ids: &[i32],
    ) -> Result<HashMap<i32, (i32, String)>, AppError> {
        let rows: Vec<(i32, i32, String)> = sqlx::query_as(
            "SELECT saved_from_collection_id, id, name FROM collections \
             WHERE saved_from_collection_id = ANY($1)",
        )
        .bind(collection_ids)
        .fetch_all(&self.pool)
        .await
        .map_err(AppError::unexpected)?;
        Ok(rows
            .into_iter()
            .map(|(source_id, id, name)| (source_id, (id, name)))
            .collect())
    }

    async fn visibility(&self, id: i32, viewer_id: i32) -> Result<Option<Visibility>, AppError> {
        let row: Option<(bool, i32, bool)> = sqlx::query_as(concat!(
            "SELECT c.is_public, c.owner_id, NOT ",
            visible_member!("$2", "c.owner_id"),
            "AS blocked FROM collections c WHERE c.id = $1"
        ))
        .bind(id)
        .bind(viewer_id)
        .fetch_optional(&self.pool)
        .await
        .map_err(AppError::unexpected)?;
        Ok(row.map(|(is_public, owner_id, blocked)| Visibility {
            is_public,
            owner_id,
            blocked,
        }))
    }

    async fn work_keys(
        &self,
        collection_id: i32,
        order: AddedOrder,
        limit: i64,
        offset: i64,
    ) -> Result<Vec<String>, AppError> {
        let sql = match order {
            AddedOrder::Newest => concat!(
                "SELECT work FROM (",
                works!(),
                ") g ORDER BY last_added DESC NULLS LAST, work LIMIT $2 OFFSET $3"
            ),
            AddedOrder::Oldest => concat!(
                "SELECT work FROM (",
                works!(),
                ") g ORDER BY first_added ASC NULLS LAST, work LIMIT $2 OFFSET $3"
            ),
            AddedOrder::Artist => titled_works!(
                "ORDER BY ",
                artist_part!("title"),
                a_to_z!(),
                ", ",
                album_part!("title"),
                a_to_z!(),
                ", work LIMIT $2 OFFSET $3"
            ),
            AddedOrder::Title => titled_works!(
                "ORDER BY ",
                album_part!("title"),
                a_to_z!(),
                ", ",
                artist_part!("title"),
                a_to_z!(),
                ", work LIMIT $2 OFFSET $3"
            ),
        };
        sqlx::query_scalar(sql)
            .bind(collection_id)
            .bind(limit)
            .bind(offset)
            .fetch_all(&self.pool)
            .await
            .map_err(AppError::unexpected)
    }

    async fn count_works(&self, collection_id: i32) -> Result<i64, AppError> {
        sqlx::query_scalar(concat!("SELECT count(*) FROM (", works!(), ") g"))
            .bind(collection_id)
            .fetch_one(&self.pool)
            .await
            .map_err(AppError::unexpected)
    }

    async fn pressings(
        &self,
        collection_id: i32,
        work_keys: &[String],
    ) -> Result<Vec<(String, Pressing)>, AppError> {
        let rows: Vec<PressingRow> = sqlx::query_as(pressing_query!(
            work_key!(),
            " = ANY($2) ORDER BY ca.created_at ASC NULLS FIRST, a.id"
        ))
        .bind(collection_id)
        .bind(work_keys)
        .fetch_all(&self.pool)
        .await
        .map_err(AppError::unexpected)?;
        self.copies_for(collection_id, rows)
            .await
            .map_err(AppError::unexpected)
    }

    async fn artists(
        &self,
        collection_id: i32,
        order: AddedOrder,
        limit: i64,
        offset: i64,
    ) -> Result<Vec<CollectionArtist>, AppError> {
        // No tie-breaker on the dates, as in the Python backend: the seeds keep them distinct
        let sql = match order {
            AddedOrder::Newest => artist_query!(
                added_dates!(),
                "ORDER BY cr.created_at DESC NULLS LAST LIMIT $2 OFFSET $3"
            ),
            AddedOrder::Oldest => artist_query!(
                added_dates!(),
                "ORDER BY cr.created_at ASC NULLS LAST LIMIT $2 OFFSET $3"
            ),
            AddedOrder::Artist | AddedOrder::Title => artist_query!(
                added_dates!(),
                "ORDER BY nullif(ar.title, '')",
                a_to_z!(),
                ", ar.id LIMIT $2 OFFSET $3"
            ),
        };
        let rows: Vec<ArtistRow> = sqlx::query_as(sql)
            .bind(collection_id)
            .bind(limit)
            .bind(offset)
            .fetch_all(&self.pool)
            .await
            .map_err(AppError::unexpected)?;
        Ok(rows.into_iter().map(CollectionArtist::from).collect())
    }

    async fn count_artists(&self, collection_id: i32) -> Result<i64, AppError> {
        sqlx::query_scalar(
            "SELECT count(artist_id) FROM collection_artist WHERE collection_id = $1",
        )
        .bind(collection_id)
        .fetch_one(&self.pool)
        .await
        .map_err(AppError::unexpected)
    }

    async fn search(
        &self,
        collection_id: i32,
        pattern: &str,
        scope: SearchScope,
    ) -> Result<SearchResults, AppError> {
        // Python catches SQLAlchemyError over the whole search: a NUL in the query finds nothing
        match self.find(collection_id, pattern, scope).await {
            Ok(results) => Ok(results),
            Err(error) => {
                tracing::error!("Error searching collection items: {error}");
                Ok(SearchResults::default())
            }
        }
    }
}

impl PgCollectionRepository {
    /// One album of the collection with its copies
    pub(crate) async fn pressing(
        &self,
        collection_id: i32,
        album_id: i32,
    ) -> Result<Option<Pressing>, AppError> {
        let rows: Vec<PressingRow> = sqlx::query_as(pressing_query!("a.id = $2"))
            .bind(collection_id)
            .bind(album_id)
            .fetch_all(&self.pool)
            .await
            .map_err(AppError::unexpected)?;
        let pressings = self
            .copies_for(collection_id, rows)
            .await
            .map_err(AppError::unexpected)?;
        Ok(pressings.into_iter().next().map(|(_, pressing)| pressing))
    }

    async fn find(
        &self,
        collection_id: i32,
        pattern: &str,
        scope: SearchScope,
    ) -> Result<SearchResults, sqlx::Error> {
        let mut results = SearchResults::default();
        if scope.albums() {
            let rows: Vec<PressingRow> =
                sqlx::query_as(pressing_query!("a.title ILIKE $2 ORDER BY a.id"))
                    .bind(collection_id)
                    .bind(pattern)
                    .fetch_all(&self.pool)
                    .await?;
            results.albums = self
                .copies_for(collection_id, rows)
                .await?
                .into_iter()
                .map(|(_, pressing)| pressing)
                .collect();
        }
        if scope.artists() {
            // Without the dates of the addition, as Python serialises the Artist alone
            let rows: Vec<ArtistRow> = sqlx::query_as(artist_query!(
                "ar.created_at, ar.updated_at",
                "AND ar.title ILIKE $2 ORDER BY ar.id"
            ))
            .bind(collection_id)
            .bind(pattern)
            .fetch_all(&self.pool)
            .await?;
            results.artists = rows.into_iter().map(CollectionArtist::from).collect();
        }
        Ok(results)
    }

    /// The pressings of the rows with their copies, keyed by work
    async fn copies_for(
        &self,
        collection_id: i32,
        rows: Vec<PressingRow>,
    ) -> Result<Vec<(String, Pressing)>, sqlx::Error> {
        let album_ids: Vec<i32> = rows.iter().map(|row| row.id).collect();
        let copies: Vec<CopyRow> = sqlx::query_as(
            "SELECT album_id, id, state_record, state_cover, acquisition_month_year, created_at, \
                updated_at \
             FROM collection_album_copies \
             WHERE collection_id = $1 AND album_id = ANY($2) ORDER BY id",
        )
        .bind(collection_id)
        .bind(&album_ids)
        .fetch_all(&self.pool)
        .await?;
        let mut copies_of: HashMap<i32, Vec<AlbumCopy>> = HashMap::new();
        for copy in copies {
            copies_of
                .entry(copy.album_id)
                .or_default()
                .push(copy.into());
        }
        Ok(rows
            .into_iter()
            .map(|row| {
                let pressing = Pressing {
                    copies: copies_of.remove(&row.id).unwrap_or_default(),
                    id: row.id,
                    external_album_id: row.external_album_id,
                    external_source: ExternalSource {
                        id: row.external_source_id,
                        name: row.external_source_name,
                    },
                    title: row.title,
                    image_url: row.image_url,
                    created_at: row.created_at,
                    updated_at: row.updated_at,
                    external_master_id: row.external_master_id,
                    pressing_confirmed: row.pressing_confirmed,
                    release_year: row.release_year,
                    country: row.country,
                    label: row.label,
                    catno: row.catno,
                    formats: row.formats.unwrap_or_default(),
                };
                (row.work, pressing)
            })
            .collect())
    }
}
