//! The queries of app/repositories/spinning_now_repository.py, and of the community scope added
//! since. Every query reads its albums from the same source, given by the same parameters:
//! $1 the member, $2 some of their collections (all of them when empty), $3 the community
//! instead of the member's own collections, $4 the community without the member's works.

use std::collections::HashMap;

use sqlx::{FromRow, PgPool};
use vinylkeeper_application::error::AppError;
use vinylkeeper_application::spinning_now::SpinningNowRepository;
use vinylkeeper_domain::spinning::{
    CollectionCount, CollectionRef, EraCount, LabelCount, MoodCount, Shuffle, SpinningAlbum,
    SpinningFilters, SpinningScope,
};

use crate::blocks::visible_member;
use crate::works::work_key;

/// One album per work of the source, the first pressing standing for the work. The community
/// is every public collection, and the album wishes of the members whose wishlist is shown with
/// them: those with a public collection, as WishlistRepository::shows_wishlist_to,
/// and none of a member blocked either way or disabled.
macro_rules! source_albums {
    () => {
        concat!(
            "(SELECT DISTINCT ON (",
            work_key!(),
            ") s.album_id ",
            "FROM (SELECT ca.album_id FROM collection_album ca ",
            "JOIN collections c ON c.id = ca.collection_id ",
            "WHERE CASE WHEN $3::bool THEN c.is_public IS TRUE AND ",
            visible_member!("$1", "c.owner_id"),
            "ELSE c.owner_id = $1 AND (cardinality($2::int4[]) = 0 OR c.id = ANY($2)) END ",
            "UNION ALL SELECT wa.id FROM wishlist w ",
            "JOIN entity_types et ON et.id = w.entity_type_id AND et.name = 'album' ",
            "JOIN albums wa ON wa.external_album_id = w.external_id ",
            "AND wa.external_source_id = w.external_source_id ",
            "WHERE $3 AND EXISTS (SELECT 1 FROM collections pc ",
            "WHERE pc.owner_id = w.user_id AND pc.is_public IS TRUE) AND ",
            visible_member!("$1", "w.user_id"),
            ") s ",
            "JOIN albums a ON a.id = s.album_id ",
            "WHERE NOT ($4::bool AND EXISTS (SELECT 1 FROM collection_album oca ",
            "JOIN collections oc ON oc.id = oca.collection_id JOIN albums oa ON oa.id = oca.album_id ",
            "WHERE oc.owner_id = $1 AND ",
            work_key!(oa),
            " = ",
            work_key!(),
            ")) ",
            "ORDER BY ",
            work_key!(),
            ", s.album_id) ua",
        )
    };
}

/// The year of the work, or of the pressing when Discogs knows no master year
macro_rules! year {
    () => {
        "coalesce(a.original_year, a.release_year)"
    };
}

/// The albums of the source matching the filters: moods $5, decades $6, genres $7
macro_rules! matching {
    () => {
        concat!(
            "FROM albums a JOIN ", source_albums!(), " ON ua.album_id = a.id ",
            "WHERE (cardinality($5::text[]) = 0 OR a.id IN (SELECT am.album_id FROM album_moods am ",
            "JOIN moods m ON m.id = am.mood_id WHERE m.name = ANY($5))) ",
            "AND (cardinality($6::int8[]) = 0 OR (", year!(), " IS NOT NULL ",
            "AND ", year!(), " / 10 * 10 = ANY($6))) ",
            "AND (cardinality($7::text[]) = 0 OR a.genres && $7)",
        )
    };
}

/// The parameters $3 and $4 of the source
fn community_flags(scope: SpinningScope) -> (bool, bool) {
    (scope.is_community(), scope.hides_owned())
}

#[derive(Clone)]
pub struct PgSpinningNowRepository {
    pool: PgPool,
}

impl PgSpinningNowRepository {
    pub fn new(pool: PgPool) -> Self {
        Self { pool }
    }
}

#[derive(FromRow)]
struct AlbumRow {
    id: i32,
    external_album_id: String,
    external_master_id: Option<String>,
    title: Option<String>,
    artist_name: Option<String>,
    image_url: Option<String>,
    original_year: Option<i16>,
    release_year: Option<i16>,
    genres: Option<Vec<String>>,
    styles: Option<Vec<String>>,
}

impl SpinningNowRepository for PgSpinningNowRepository {
    async fn count_albums(
        &self,
        member_id: i32,
        scope: SpinningScope,
        collections: &[i32],
    ) -> Result<i64, AppError> {
        let (community, hide_owned) = community_flags(scope);
        sqlx::query_scalar(concat!("SELECT count(*) FROM ", source_albums!()))
            .bind(member_id)
            .bind(collections)
            .bind(community)
            .bind(hide_owned)
            .fetch_one(&self.pool)
            .await
            .map_err(AppError::unexpected)
    }

    async fn moods(
        &self,
        member_id: i32,
        scope: SpinningScope,
        collections: &[i32],
    ) -> Result<Vec<MoodCount>, AppError> {
        let (community, hide_owned) = community_flags(scope);
        let rows: Vec<(String, Option<String>, i64)> = sqlx::query_as(concat!(
            "SELECT m.name, m.description, count(*) FROM ",
            source_albums!(),
            " JOIN album_moods am ON am.album_id = ua.album_id JOIN moods m ON m.id = am.mood_id ",
            "GROUP BY m.name, m.description ORDER BY count(*) DESC, m.name",
        ))
        .bind(member_id)
        .bind(collections)
        .bind(community)
        .bind(hide_owned)
        .fetch_all(&self.pool)
        .await
        .map_err(AppError::unexpected)?;
        Ok(rows
            .into_iter()
            .map(|(name, description, count)| MoodCount {
                name,
                description,
                count,
            })
            .collect())
    }

    async fn eras(
        &self,
        member_id: i32,
        scope: SpinningScope,
        collections: &[i32],
    ) -> Result<Vec<EraCount>, AppError> {
        let (community, hide_owned) = community_flags(scope);
        let rows: Vec<(i32, i64)> = sqlx::query_as(concat!(
            "SELECT ",
            year!(),
            " / 10 * 10 AS decade, count(*) FROM ",
            source_albums!(),
            " JOIN albums a ON a.id = ua.album_id WHERE ",
            year!(),
            " IS NOT NULL ",
            "GROUP BY decade ORDER BY decade",
        ))
        .bind(member_id)
        .bind(collections)
        .bind(community)
        .bind(hide_owned)
        .fetch_all(&self.pool)
        .await
        .map_err(AppError::unexpected)?;
        Ok(rows
            .into_iter()
            .map(|(decade, count)| EraCount { decade, count })
            .collect())
    }

    async fn genres(
        &self,
        member_id: i32,
        scope: SpinningScope,
        collections: &[i32],
    ) -> Result<Vec<LabelCount>, AppError> {
        let (community, hide_owned) = community_flags(scope);
        let rows: Vec<(String, i64)> = sqlx::query_as(concat!(
            "SELECT genre.value, count(*) FROM ",
            source_albums!(),
            " JOIN albums a ON a.id = ua.album_id ",
            "JOIN unnest(a.genres) AS genre(value) ON genre.value IS NOT NULL ",
            "GROUP BY genre.value ORDER BY count(*) DESC, genre.value",
        ))
        .bind(member_id)
        .bind(collections)
        .bind(community)
        .bind(hide_owned)
        .fetch_all(&self.pool)
        .await
        .map_err(AppError::unexpected)?;
        Ok(rows
            .into_iter()
            .map(|(label, count)| LabelCount { label, count })
            .collect())
    }

    async fn collections(&self, member_id: i32) -> Result<Vec<CollectionCount>, AppError> {
        let rows: Vec<(i32, String, i64)> = sqlx::query_as(concat!(
            "SELECT c.id, c.name, count(DISTINCT ", work_key!(), ") FROM collections c ",
            "JOIN collection_album ca ON ca.collection_id = c.id JOIN albums a ON a.id = ca.album_id ",
            "WHERE c.owner_id = $1 GROUP BY c.id, c.name ORDER BY c.name",
        ))
        .bind(member_id)
        .fetch_all(&self.pool)
        .await
        .map_err(AppError::unexpected)?;
        Ok(rows
            .into_iter()
            .map(|(id, name, count)| CollectionCount { id, name, count })
            .collect())
    }

    async fn count_matching(
        &self,
        member_id: i32,
        filters: &SpinningFilters,
    ) -> Result<i64, AppError> {
        let (community, hide_owned) = community_flags(filters.scope);
        sqlx::query_scalar(concat!("SELECT count(*) ", matching!()))
            .bind(member_id)
            .bind(chosen_collections(filters))
            .bind(community)
            .bind(hide_owned)
            .bind(&filters.moods)
            .bind(&filters.decades)
            .bind(&filters.genres)
            .fetch_one(&self.pool)
            .await
            .map_err(AppError::unexpected)
    }

    async fn pick(
        &self,
        member_id: i32,
        filters: &SpinningFilters,
        limit: i64,
        shuffle: Option<&Shuffle>,
    ) -> Result<Vec<SpinningAlbum>, AppError> {
        let (community, hide_owned) = community_flags(filters.scope);
        // Without a seed a new draw each time, as before the pages. With one, the order of the
        // shuffle: the same for every page, ties broken by id.
        let rows: Vec<AlbumRow> = sqlx::query_as(concat!(
            "SELECT a.id, a.external_album_id, a.external_master_id, a.title, a.artist_name, ",
            "a.image_url, a.original_year, a.release_year, a.genres, a.styles ",
            matching!(),
            " ORDER BY md5(coalesce($10::text, random()::text) || a.id::text), a.id ",
            "LIMIT $8 OFFSET $9",
        ))
        .bind(member_id)
        .bind(chosen_collections(filters))
        .bind(community)
        .bind(hide_owned)
        .bind(&filters.moods)
        .bind(&filters.decades)
        .bind(&filters.genres)
        .bind(limit)
        .bind(shuffle.map_or(0, |shuffle| shuffle.offset(limit)))
        .bind(shuffle.map(Shuffle::seed))
        .fetch_all(&self.pool)
        .await
        .map_err(AppError::unexpected)?;
        let ids: Vec<i32> = rows.iter().map(|row| row.id).collect();
        let mut moods = self.moods_by_album(&ids).await?;
        let mut collections = self.collections_by_album(member_id, &ids).await?;
        Ok(rows
            .into_iter()
            .map(|row| SpinningAlbum {
                moods: moods.remove(&row.id).unwrap_or_default(),
                collections: collections.remove(&row.id).unwrap_or_default(),
                id: row.id,
                external_album_id: row.external_album_id,
                external_master_id: row.external_master_id,
                title: row.title,
                artist_name: row.artist_name,
                image_url: row.image_url,
                original_year: row.original_year,
                release_year: row.release_year,
                genres: row.genres,
                styles: row.styles,
            })
            .collect())
    }
}

impl PgSpinningNowRepository {
    async fn moods_by_album(&self, ids: &[i32]) -> Result<HashMap<i32, Vec<String>>, AppError> {
        let rows: Vec<(i32, String)> = sqlx::query_as(concat!(
            "SELECT am.album_id, m.name FROM album_moods am JOIN moods m ON m.id = am.mood_id ",
            "WHERE am.album_id = ANY($1) ORDER BY am.album_id, m.name",
        ))
        .bind(ids)
        .fetch_all(&self.pool)
        .await
        .map_err(AppError::unexpected)?;
        let mut moods: HashMap<i32, Vec<String>> = HashMap::new();
        for (album_id, name) in rows {
            moods.entry(album_id).or_default().push(name);
        }
        Ok(moods)
    }

    /// The member's own collections holding each album or another pressing of its work
    async fn collections_by_album(
        &self,
        member_id: i32,
        ids: &[i32],
    ) -> Result<HashMap<i32, Vec<CollectionRef>>, AppError> {
        let rows: Vec<(i32, i32, String)> = sqlx::query_as(concat!(
            "SELECT DISTINCT p.id, c.id, c.name FROM albums p ",
            "JOIN albums a ON ",
            work_key!(),
            " = coalesce(p.external_master_id, 'release:' || p.id::text) ",
            "JOIN collection_album ca ON ca.album_id = a.id ",
            "JOIN collections c ON c.id = ca.collection_id ",
            "WHERE c.owner_id = $1 AND p.id = ANY($2) ORDER BY p.id, c.name, c.id",
        ))
        .bind(member_id)
        .bind(ids)
        .fetch_all(&self.pool)
        .await
        .map_err(AppError::unexpected)?;
        let mut collections: HashMap<i32, Vec<CollectionRef>> = HashMap::new();
        for (album_id, id, name) in rows {
            collections
                .entry(album_id)
                .or_default()
                .push(CollectionRef { id, name });
        }
        Ok(collections)
    }
}

/// The collections of the filters, already checked to fit in int4
fn chosen_collections(filters: &SpinningFilters) -> Vec<i32> {
    filters
        .collection_ids
        .iter()
        .filter_map(|id| i32::try_from(*id).ok())
        .collect()
}
