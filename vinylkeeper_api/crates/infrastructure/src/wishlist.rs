//! The wishlist table, read with the queries of app/repositories/wishlist_repository.py

use sqlx::PgPool;
use time::OffsetDateTime;
use vinylkeeper_application::collections::AddedOrder;
use vinylkeeper_application::error::AppError;
use vinylkeeper_application::wishlist::WishlistRepository;
use vinylkeeper_domain::collections::SharedItem;
use vinylkeeper_domain::discogs::{DiscogsReference, EntityKind};
use vinylkeeper_domain::wishlist::{Wish, WishedPressing, WishlistCard};

use crate::blocks::visible_member;
use crate::catalog;
use crate::works::{a_to_z, album_part, artist_part, work_key};

#[derive(Clone)]
pub struct PgWishlistRepository {
    pool: PgPool,
}

impl PgWishlistRepository {
    pub fn new(pool: PgPool) -> Self {
        Self { pool }
    }
}

/// The wishes of the member $1 with their work, and the filter given, followed by the given
/// clauses, as a literal. The album of a wish is the same release from the same source, for a
/// wish of an album: an artist id may be the same number as a release id. Without an album, the
/// wish is a work of its own.
macro_rules! wishes {
    (filter: $filter:expr, $($clauses:expr),+) => {
        concat!(
            "WITH wishes AS (SELECT coalesce(CASE WHEN a.id IS NOT NULL THEN ",
            work_key!(),
            " END, 'item:' || w.id::text) AS work, ",
            "coalesce(nullif(a.title, ''), w.title) AS title, w.image_url, w.created_at, w.id, ",
            "w.external_id, et.name AS entity_type, a.release_year, a.country, a.label, a.catno, ",
            "coalesce(a.formats, '{}') AS formats ",
            "FROM wishlist w JOIN entity_types et ON et.id = w.entity_type_id ",
            "LEFT JOIN albums a ON a.external_album_id = w.external_id ",
            "AND a.external_source_id = w.external_source_id AND et.name = 'album' ",
            "WHERE w.user_id = $1",
            $filter,
            ") ",
            $($clauses),+
        )
    };
    ($($clauses:expr),+) => {
        wishes!(filter: "", $($clauses),+)
    };
}

/// The search $2, when there is one, as the Python backend writes it: `ilike(f"%{search}%")`
macro_rules! searched_wishes {
    ($($clauses:expr),+) => {
        wishes!(
            filter: " AND ($2::text IS NULL OR w.title ILIKE ('%' || $2 || '%'))",
            $($clauses),+
        )
    };
}

/// One page of cards in the order given, then their wishes, first added first. The order reads the
/// dates of the groups, or the columns given with it.
macro_rules! cards_query {
    ($order:expr) => {
        cards_query!(columns: "", $order)
    };
    (columns: $columns:expr, $order:expr) => {
        searched_wishes!(
            ", groups AS (SELECT work, min(created_at) AS first_added, ",
            "max(created_at) AS last_added",
            $columns,
            " FROM wishes GROUP BY work), ",
            "page AS (SELECT work, row_number() OVER (ORDER BY ",
            $order,
            ", work) AS position FROM groups ORDER BY ",
            $order,
            ", work LIMIT $3 OFFSET $4) ",
            "SELECT p.position, w.id, w.external_id, w.entity_type, w.title, w.image_url, ",
            "w.created_at, w.release_year, w.country, w.label, w.catno, w.formats ",
            "FROM page p JOIN wishes w USING (work) ORDER BY p.position, w.created_at, w.id"
        )
    };
}

/// The cards from A to Z, by the columns `artist` and `album` in the order given: the two parts of
/// the title shown, that of the first wish. The name of an artist is never split.
macro_rules! titled_cards_query {
    ($first:literal, $second:literal) => {
        cards_query!(
            columns: concat!(
                ", (array_agg(CASE WHEN entity_type = 'album' THEN ",
                artist_part!("nullif(title, '')"),
                " ELSE nullif(title, '') END ORDER BY created_at, id))[1] AS artist, ",
                "(array_agg(CASE WHEN entity_type = 'album' THEN ",
                album_part!("nullif(title, '')"),
                " ELSE nullif(title, '') END ORDER BY created_at, id))[1] AS album"
            ),
            concat!($first, a_to_z!(), ", ", $second, a_to_z!())
        )
    };
}

#[derive(sqlx::FromRow)]
struct CardRow {
    position: i64,
    id: i32,
    external_id: String,
    entity_type: String,
    title: Option<String>,
    image_url: Option<String>,
    created_at: OffsetDateTime,
    release_year: Option<i16>,
    country: Option<String>,
    label: Option<String>,
    catno: Option<String>,
    formats: Vec<String>,
}

impl From<CardRow> for WishedPressing {
    fn from(row: CardRow) -> Self {
        Self {
            id: row.id,
            external_id: row.external_id,
            title: row.title.unwrap_or_default(),
            image_url: row.image_url,
            created_at: row.created_at,
            release_year: row.release_year,
            country: row.country,
            label: row.label,
            catno: row.catno,
            formats: row.formats,
        }
    }
}

/// The rows of one card come together, first added first: the first one stands for the card
fn cards(rows: Vec<CardRow>) -> Vec<WishlistCard> {
    let mut cards: Vec<(i64, WishlistCard)> = Vec::new();
    for row in rows {
        match cards.last_mut() {
            Some((position, card)) if *position == row.position => {
                card.pressings_count += 1;
                if card.entity_type == "album" {
                    card.pressings.push(row.into());
                }
            }
            _ => {
                let position = row.position;
                let mut card = WishlistCard {
                    id: row.id,
                    entity_type: row.entity_type.clone(),
                    external_id: row.external_id.clone(),
                    title: row.title.clone().unwrap_or_default(),
                    image_url: row.image_url.clone(),
                    created_at: row.created_at,
                    pressings_count: 1,
                    pressings: Vec::new(),
                };
                if card.entity_type == "album" {
                    card.pressings.push(row.into());
                }
                cards.push((position, card));
            }
        }
    }
    cards.into_iter().map(|(_, card)| card).collect()
}

/// A wishlist row with the lowercase names of its kind and source, "unknown" when it has none,
/// followed by the given clause
macro_rules! wish_row {
    ($clause:literal) => {
        concat!(
            "SELECT w.id, w.external_id, w.title, w.image_url, w.created_at, ",
            "coalesce(lower(et.name), 'unknown') AS entity_type, ",
            "coalesce(lower(s.name), 'unknown') AS source ",
            "FROM wishlist w ",
            "LEFT JOIN entity_types et ON et.id = w.entity_type_id ",
            "LEFT JOIN external_sources s ON s.id = w.external_source_id ",
            $clause
        )
    };
}

#[derive(sqlx::FromRow)]
struct WishRow {
    id: i32,
    external_id: String,
    title: Option<String>,
    image_url: Option<String>,
    created_at: OffsetDateTime,
    entity_type: String,
    source: String,
}

impl From<WishRow> for Wish {
    fn from(row: WishRow) -> Self {
        Self {
            id: row.id,
            external_id: row.external_id,
            title: row.title,
            image_url: row.image_url,
            created_at: row.created_at,
            entity_type: row.entity_type,
            source: row.source,
        }
    }
}

impl WishlistRepository for PgWishlistRepository {
    async fn member_by_uuid(&self, user_uuid: &str) -> Result<Option<i32>, AppError> {
        sqlx::query_scalar("SELECT id FROM users WHERE user_uuid = $1::uuid")
            .bind(user_uuid)
            .fetch_optional(&self.pool)
            .await
            .map_err(AppError::unexpected)
    }

    async fn shows_wishlist_to(&self, member_id: i32, viewer_id: i32) -> Result<bool, AppError> {
        sqlx::query_scalar(concat!(
            "SELECT EXISTS (SELECT 1 FROM collections WHERE owner_id = $1 AND is_public IS TRUE) ",
            "AND ",
            visible_member!("$2", "$1"),
        ))
        .bind(member_id)
        .bind(viewer_id)
        .fetch_one(&self.pool)
        .await
        .map_err(AppError::unexpected)
    }

    async fn owner_of(&self, wish_id: i32) -> Result<Option<i32>, AppError> {
        sqlx::query_scalar("SELECT user_id FROM wishlist WHERE id = $1")
            .bind(wish_id)
            .fetch_optional(&self.pool)
            .await
            .map_err(AppError::unexpected)
    }

    async fn wish(&self, wish_id: i32) -> Result<Option<Wish>, AppError> {
        sqlx::query_as::<_, WishRow>(wish_row!("WHERE w.id = $1"))
            .bind(wish_id)
            .fetch_optional(&self.pool)
            .await
            .map(|row| row.map(Into::into))
            .map_err(AppError::unexpected)
    }

    async fn wish_for(
        &self,
        member_id: i32,
        external_id: &str,
        kind: EntityKind,
    ) -> Result<Option<Wish>, AppError> {
        sqlx::query_as::<_, WishRow>(wish_row!(
            "WHERE w.user_id = $1 AND w.external_id = $2 AND et.name = $3"
        ))
        .bind(member_id)
        .bind(external_id)
        .bind(kind.name())
        .fetch_optional(&self.pool)
        .await
        .map(|row| row.map(Into::into))
        .map_err(AppError::unexpected)
    }

    async fn add(
        &self,
        member_id: i32,
        reference: &DiscogsReference,
    ) -> Result<Option<Wish>, AppError> {
        let mut tx = self.pool.begin().await.map_err(AppError::unexpected)?;
        let source_id = catalog::source_id(&mut tx).await?;
        let kind_id = catalog::entity_type_id(&mut tx, reference.kind).await?;
        catalog::ensure(&mut tx, reference, source_id).await?;
        let wish_id: Option<i32> = sqlx::query_scalar(
            "INSERT INTO wishlist \
                (user_id, external_id, entity_type_id, title, image_url, external_source_id) \
             VALUES ($1, $2, $3, $4, $5, $6) \
             ON CONFLICT ON CONSTRAINT uq_wishlist_user_entity_source DO NOTHING RETURNING id",
        )
        .bind(member_id)
        .bind(&reference.external_id)
        .bind(kind_id)
        .bind(reference.clean_title())
        .bind(&reference.image_url)
        .bind(source_id)
        .fetch_optional(&mut *tx)
        .await
        .map_err(AppError::unexpected)?;
        tx.commit().await.map_err(AppError::unexpected)?;
        match wish_id {
            Some(wish_id) => self.wish(wish_id).await,
            None => Ok(None),
        }
    }

    async fn remove(&self, member_id: i32, wish_id: i32) -> Result<bool, AppError> {
        sqlx::query("DELETE FROM wishlist WHERE id = $1 AND user_id = $2")
            .bind(wish_id)
            .bind(member_id)
            .execute(&self.pool)
            .await
            .map(|done| done.rows_affected() > 0)
            .map_err(AppError::unexpected)
    }

    async fn count_cards(&self, member_id: i32, search: Option<&str>) -> Result<i64, AppError> {
        sqlx::query_scalar(searched_wishes!("SELECT count(DISTINCT work) FROM wishes"))
            .bind(member_id)
            .bind(search)
            .fetch_one(&self.pool)
            .await
            .map_err(AppError::unexpected)
    }

    async fn cards(
        &self,
        member_id: i32,
        search: Option<&str>,
        order: AddedOrder,
        limit: i64,
        offset: i64,
    ) -> Result<Vec<WishlistCard>, AppError> {
        let sql = match order {
            AddedOrder::Newest => cards_query!("last_added DESC"),
            AddedOrder::Oldest => cards_query!("first_added ASC"),
            AddedOrder::Artist => titled_cards_query!("artist", "album"),
            AddedOrder::Title => titled_cards_query!("album", "artist"),
        };
        let rows: Vec<CardRow> = sqlx::query_as(sql)
            .bind(member_id)
            .bind(search)
            .bind(limit)
            .bind(offset)
            .fetch_all(&self.pool)
            .await
            .map_err(AppError::unexpected)?;
        Ok(cards(rows))
    }

    async fn first_items(
        &self,
        member_id: i32,
        limit: i64,
        offset: i64,
    ) -> Result<Vec<SharedItem>, AppError> {
        let rows: Vec<(Option<String>, Option<String>)> = sqlx::query_as(wishes!(
            "SELECT f.title, f.image_url ",
            "FROM (SELECT work, max(created_at) AS last_added FROM wishes GROUP BY work) g ",
            "CROSS JOIN LATERAL (SELECT title, image_url FROM wishes i WHERE i.work = g.work ",
            "ORDER BY i.created_at, i.id LIMIT 1) f ",
            "ORDER BY g.last_added DESC, g.work LIMIT $2 OFFSET $3"
        ))
        .bind(member_id)
        .bind(limit)
        .bind(offset)
        .fetch_all(&self.pool)
        .await
        .map_err(AppError::unexpected)?;
        Ok(rows
            .into_iter()
            .map(|(title, image_url)| SharedItem { title, image_url })
            .collect())
    }
}
