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
