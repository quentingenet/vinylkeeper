//! The key of a work (app/repositories/work_queries.py): the Discogs master, or the release alone
//! without one. The same text in every query, as SQLAlchemy renders it: a GROUP BY and its
//! ORDER BY must name the very same expression. A macro, so that queries stay literals.

/// The key of the album `a`, or of the album of the alias given
macro_rules! work_key {
    () => {
        "coalesce(a.external_master_id, 'release:' || a.id::text)"
    };
    ($album:ident) => {
        concat!(
            "coalesce(",
            stringify!($album),
            ".external_master_id, 'release:' || ",
            stringify!($album),
            ".id::text)",
        )
    };
}
pub(crate) use work_key;

/// The artist of a title stored as "Artist - Title", split as the cards show it: only the first
/// separator counts, and a title without one is taken whole
macro_rules! artist_part {
    ($title:expr) => {
        concat!(
            "CASE WHEN strpos(",
            $title,
            ", ' - ') > 1 THEN left(",
            $title,
            ", strpos(",
            $title,
            ", ' - ') - 1) ELSE ",
            $title,
            " END"
        )
    };
}
pub(crate) use artist_part;

/// What follows the artist in a title stored as "Artist - Title", see artist_part
macro_rules! album_part {
    ($title:expr) => {
        concat!(
            "CASE WHEN strpos(",
            $title,
            ", ' - ') > 1 THEN substr(",
            $title,
            ", strpos(",
            $title,
            ", ' - ') + 3) ELSE ",
            $title,
            " END"
        )
    };
}
pub(crate) use album_part;

/// From A to Z whatever the case and the accents, in the Unicode order of ICU: the collation of
/// the database may be that of bytes. Articles count, a missing title comes last.
macro_rules! a_to_z {
    () => {
        " COLLATE \"und-x-icu\" ASC NULLS LAST"
    };
}
pub(crate) use a_to_z;
