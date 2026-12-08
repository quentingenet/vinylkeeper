//! A member creates their collections, renames them, describes them and opens or closes them to
//! the community (create_collection and update_collection of app/services/collection_service.py).

use std::future::Future;

use vinylkeeper_domain::discogs::DiscogsReference;
use vinylkeeper_domain::records::{Pressing, VinylState};
use vinylkeeper_domain::text::{python_repr, python_strip};

use crate::error::AppError;

/// A collection as its owner creates it, validated like CollectionCreate
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewCollection {
    /// Stripped, never blank
    pub name: String,
    pub description: Option<String>,
    pub is_public: bool,
    pub mood_id: Option<i64>,
    /// Ids above 0, as sent: unknown ones are left out
    pub album_ids: Vec<i64>,
    pub artist_ids: Vec<i64>,
}

/// The keys of CollectionUpdate. A key left out is None, a key sent as null is Some(None).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CollectionChanges {
    /// As sent: the model strips it when it is written
    pub name: Option<Option<String>>,
    pub description: Option<Option<String>>,
    pub is_public: Option<Option<bool>>,
    pub mood_id: Option<Option<i64>>,
}

/// The changes as they are written: the name stripped, the mood an integer of the table
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct StoredChanges {
    pub name: Option<String>,
    pub description: Option<Option<String>>,
    pub is_public: Option<Option<bool>>,
    pub mood_id: Option<Option<i32>>,
}

/// CollectionAlbumCopyData: the keys sent, null included. A new copy takes None for the others.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CopyData {
    pub state_record: Option<Option<VinylState>>,
    pub state_cover: Option<Option<VinylState>>,
    pub acquisition_month_year: Option<Option<String>>,
}

/// How a collection relates to saves
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SaveLinks {
    /// The collection it is a save of, while that one exists
    pub saved_from: Option<i32>,
    /// Its own save, id and name: one at most, a unique index sees to it
    pub save: Option<(i32, String)>,
}

pub trait CollectionEditRepository: Send + Sync {
    /// The owner and the name of a collection
    fn owner_and_name(
        &self,
        collection_id: i32,
    ) -> impl Future<Output = Result<Option<(i32, String)>, AppError>> + Send;

    /// The collection of the owner with exactly this name
    fn named(
        &self,
        owner_id: i32,
        name: &str,
    ) -> impl Future<Output = Result<Option<i32>, AppError>> + Send;

    /// Creates the collection with the known albums, each with a first copy, and the known
    /// artists, in one transaction. Like the Python repository, a constraint refusing the
    /// collection is a duplicate name, whatever the constraint. Python builds the whole response
    /// before the commit: an album or an artist that its schema refuses undoes everything,
    /// once the id is taken.
    fn create(
        &self,
        owner_id: i32,
        collection: &NewCollection,
        mood_id: Option<i32>,
    ) -> impl Future<Output = Result<i32, AppError>> + Send;

    /// The database removes its records, copies, artists, likes and reports with it; its saved
    /// copies lose their link to it
    fn delete(&self, collection_id: i32) -> impl Future<Output = Result<(), AppError>> + Send;

    /// Its copies go with it. False when the album was not there.
    fn remove_album(
        &self,
        collection_id: i32,
        album_id: i32,
    ) -> impl Future<Output = Result<bool, AppError>> + Send;

    fn remove_artist(
        &self,
        collection_id: i32,
        artist_id: i32,
    ) -> impl Future<Output = Result<(), AppError>> + Send;

    /// The ids of the copies of an album in a collection, by id; None when it is not there
    fn copy_ids(
        &self,
        collection_id: i32,
        album_id: i32,
    ) -> impl Future<Output = Result<Option<Vec<i32>>, AppError>> + Send;

    /// The album of the collection as its responses show it, with its copies
    fn pressing(
        &self,
        collection_id: i32,
        album_id: i32,
    ) -> impl Future<Output = Result<Option<Pressing>, AppError>> + Send;

    /// Each write on the copies of an album also moves its updated_at in the collection
    fn add_copy(
        &self,
        collection_id: i32,
        album_id: i32,
        data: &CopyData,
    ) -> impl Future<Output = Result<(), AppError>> + Send;

    /// Writes the keys sent; the copy's updated_at moves on in any case
    fn update_copy(
        &self,
        collection_id: i32,
        album_id: i32,
        copy_id: i32,
        data: &CopyData,
    ) -> impl Future<Output = Result<(), AppError>> + Send;

    fn delete_copy(
        &self,
        collection_id: i32,
        album_id: i32,
        copy_id: i32,
    ) -> impl Future<Output = Result<(), AppError>> + Send;

    /// The owner states that this release is the pressing on their shelf
    fn confirm_pressing(
        &self,
        collection_id: i32,
        album_id: i32,
    ) -> impl Future<Output = Result<(), AppError>> + Send;

    /// Points the album of the collection to the release of the reference, recorded when unknown,
    /// its pressing confirmed. Its copies, their condition and the date it was added are kept;
    /// when that release is in the collection already, the copies are gathered under it. The id
    /// of the release's album, or None when the album is not in the collection (nothing is
    /// written then).
    fn replace_album(
        &self,
        collection_id: i32,
        album_id: i32,
        reference: &DiscogsReference,
    ) -> impl Future<Output = Result<Option<i32>, AppError>> + Send;

    /// Writes the keys sent. Nothing is written, updated_at included, when no value differs
    /// (SQLAlchemy emits no UPDATE then).
    fn update(
        &self,
        collection_id: i32,
        changes: &StoredChanges,
    ) -> impl Future<Output = Result<(), AppError>> + Send;

    fn save_links(
        &self,
        collection_id: i32,
    ) -> impl Future<Output = Result<SaveLinks, AppError>> + Send;

    /// The day in Paris, read from the database clock like the backends' sessions
    fn paris_today(&self) -> impl Future<Output = Result<String, AppError>> + Send;

    /// The names of the owner's collections that begin with the prefix, case included
    fn names_starting_with(
        &self,
        owner_id: i32,
        prefix: &str,
    ) -> impl Future<Output = Result<Vec<String>, AppError>> + Send;

    /// A private copy of the collection, its description and mood included, with every record
    /// (pressing confirmations and dates kept), each copy with its condition and acquisition
    /// month, and its artists, in one transaction. A constraint refusing it is a duplicate name.
    fn save_copy(
        &self,
        source_id: i32,
        name: &str,
    ) -> impl Future<Output = Result<i32, AppError>> + Send;
}

pub struct CollectionEditService<R> {
    repository: R,
}

impl<R: CollectionEditRepository> CollectionEditService<R> {
    pub fn new(repository: R) -> Self {
        Self { repository }
    }

    /// Returns the id of the new collection
    pub async fn create(&self, owner_id: i32, collection: &NewCollection) -> Result<i32, AppError> {
        if self
            .repository
            .named(owner_id, &collection.name)
            .await?
            .is_some()
        {
            return Err(duplicate_name(&collection.name));
        }
        let mood_id = collection.mood_id.map(table_int).transpose()?;
        self.repository.create(owner_id, collection, mood_id).await
    }

    pub async fn update(
        &self,
        member_id: i32,
        collection_id: i32,
        changes: CollectionChanges,
    ) -> Result<(), AppError> {
        let current_name = self.owned(member_id, collection_id).await?;
        // Checked as sent: a name that differs only by its spaces fails on the constraint
        if let Some(Some(name)) = &changes.name
            && *name != current_name
            && let Some(other) = self.repository.named(member_id, name).await?
            && other != collection_id
        {
            return Err(duplicate_name(name));
        }
        let stored = StoredChanges {
            name: changes.name.map(model_name).transpose()?,
            description: changes.description,
            is_public: changes.is_public,
            mood_id: changes
                .mood_id
                .map(|mood_id| mood_id.map(table_int).transpose())
                .transpose()?,
        };
        self.repository.update(collection_id, &stored).await
    }

    pub async fn delete(&self, member_id: i32, collection_id: i32) -> Result<(), AppError> {
        self.owned(member_id, collection_id).await?;
        self.repository.delete(collection_id).await
    }

    /// A private copy of one of the member's collections, "SAVE <name> (<day in Paris>)". One
    /// save per collection, and a save is not saved again. Returns its id and name.
    pub async fn save_copy(
        &self,
        member_id: i32,
        collection_id: i32,
    ) -> Result<(i32, String), AppError> {
        let name = self.owned(member_id, collection_id).await?;
        let links = self.repository.save_links(collection_id).await?;
        if links.saved_from.is_some() {
            return Err(AppError::AlreadyASave { collection_id });
        }
        if let Some((save_id, save_name)) = links.save {
            return Err(AppError::AlreadySaved {
                collection_id,
                save_id,
                save_name,
            });
        }
        let today = self.repository.paris_today().await?;
        let base = save_base_name(&name, &today);
        let taken = self
            .repository
            .names_starting_with(member_id, &base)
            .await?;
        let name = model_name(Some(free_name(base, &taken)))?;
        let id = self.repository.save_copy(collection_id, &name).await?;
        tracing::info!(
            "Collection {collection_id} saved as {} (id {id})",
            python_repr(&name)
        );
        Ok((id, name))
    }

    /// An album that is not in the collection is no error
    pub async fn remove_album(
        &self,
        member_id: i32,
        collection_id: i32,
        album_id: i64,
    ) -> Result<(), AppError> {
        self.owned(member_id, collection_id).await?;
        let album_id = table_int(album_id)?;
        if !self
            .repository
            .remove_album(collection_id, album_id)
            .await?
        {
            tracing::warn!(
                "Album {album_id} not found in collection {collection_id}, skipping delete"
            );
        }
        Ok(())
    }

    pub async fn remove_artist(
        &self,
        member_id: i32,
        collection_id: i32,
        artist_id: i64,
    ) -> Result<(), AppError> {
        self.owned(member_id, collection_id).await?;
        self.repository
            .remove_artist(collection_id, table_int(artist_id)?)
            .await
    }

    /// Another copy of an album already in the collection. The ids of these routes have no
    /// lower bound: 0 or -1 is an unknown collection or album.
    pub async fn add_copy(
        &self,
        member_id: i32,
        collection_id: i64,
        album_id: i64,
        data: &CopyData,
    ) -> Result<Pressing, AppError> {
        let (collection_id, album_id, _) =
            self.owned_album(member_id, collection_id, album_id).await?;
        self.repository
            .add_copy(collection_id, album_id, data)
            .await?;
        self.pressing(collection_id, album_id).await
    }

    pub async fn update_copy(
        &self,
        member_id: i32,
        collection_id: i64,
        album_id: i64,
        copy_id: i64,
        data: &CopyData,
    ) -> Result<Pressing, AppError> {
        let (collection_id, album_id, copies) =
            self.owned_album(member_id, collection_id, album_id).await?;
        let copy_id = find_copy(&copies, copy_id)?;
        self.repository
            .update_copy(collection_id, album_id, copy_id, data)
            .await?;
        self.pressing(collection_id, album_id).await
    }

    /// The last copy stays: removing the album is a separate action
    pub async fn delete_copy(
        &self,
        member_id: i32,
        collection_id: i64,
        album_id: i64,
        copy_id: i64,
    ) -> Result<Pressing, AppError> {
        let (collection_id, album_id, copies) =
            self.owned_album(member_id, collection_id, album_id).await?;
        let found = find_copy(&copies, copy_id)?;
        if copies.len() == 1 {
            return Err(AppError::LastCopy {
                album_id: i64::from(album_id),
                copy_id,
            });
        }
        self.repository
            .delete_copy(collection_id, album_id, found)
            .await?;
        self.pressing(collection_id, album_id).await
    }

    pub async fn confirm_pressing(
        &self,
        member_id: i32,
        collection_id: i64,
        album_id: i64,
    ) -> Result<Pressing, AppError> {
        let (collection_id, album_id, _) =
            self.owned_album(member_id, collection_id, album_id).await?;
        self.repository
            .confirm_pressing(collection_id, album_id)
            .await?;
        self.pressing(collection_id, album_id).await
    }

    /// The release actually on the owner's shelf instead of the one picked by mistake
    /// (replace_pressing of app/services/external_reference_service.py)
    pub async fn replace_pressing(
        &self,
        member_id: i32,
        collection_id: i64,
        album_id: i64,
        reference: &DiscogsReference,
    ) -> Result<Pressing, AppError> {
        let collection_id = table_int(collection_id)?;
        // The check of that service: a ForbiddenError, not the owner error of the copy routes
        let (owner_id, _) = self.repository.owner_and_name(collection_id).await?.ok_or(
            AppError::ResourceNotFound {
                resource: "Collection",
                id: i64::from(collection_id),
            },
        )?;
        if owner_id != member_id {
            return Err(AppError::NotCollectionOwner { collection_id });
        }
        let replaced = table_int(album_id)?;
        let album = self
            .repository
            .replace_album(collection_id, replaced, reference)
            .await?
            .ok_or(AppError::ResourceNotFound {
                resource: "Album",
                id: album_id,
            })?;
        self.pressing(collection_id, album).await
    }

    /// An album of a collection the member owns, with the ids of its copies
    async fn owned_album(
        &self,
        member_id: i32,
        collection_id: i64,
        album_id: i64,
    ) -> Result<(i32, i32, Vec<i32>), AppError> {
        let collection_id = table_int(collection_id)?;
        self.owned(member_id, collection_id).await?;
        let album = table_int(album_id)?;
        let copies = self
            .repository
            .copy_ids(collection_id, album)
            .await?
            .ok_or(AppError::ResourceNotFound {
                resource: "Album",
                id: album_id,
            })?;
        Ok((collection_id, album, copies))
    }

    /// Read after the commit, as in the Python backend: an album its schema refuses is a bare
    /// 500, the write stays
    async fn pressing(&self, collection_id: i32, album_id: i32) -> Result<Pressing, AppError> {
        let pressing = self
            .repository
            .pressing(collection_id, album_id)
            .await?
            .ok_or_else(|| {
                AppError::unexpected(std::io::Error::other(format!(
                    "album {album_id} left collection {collection_id}"
                )))
            })?;
        if !pressing.has_numeric_external_id() {
            return Err(AppError::unexpected(std::io::Error::other(format!(
                "response validation failed: album {album_id} has external id {:?}",
                pressing.external_album_id
            ))));
        }
        Ok(pressing)
    }

    /// 404 for an unknown collection, 403 for one of another member. Returns its name.
    async fn owned(&self, member_id: i32, collection_id: i32) -> Result<String, AppError> {
        let (owner_id, name) = self.repository.owner_and_name(collection_id).await?.ok_or(
            AppError::ResourceNotFound {
                resource: "Collection",
                id: i64::from(collection_id),
            },
        )?;
        if owner_id != member_id {
            return Err(AppError::CollectionForbidden {
                message: "You don't own this collection",
                collection_id,
            });
        }
        Ok(name)
    }
}

/// A copy of the album, by its id as sent: one beyond the integer columns is just not found
fn find_copy(copies: &[i32], copy_id: i64) -> Result<i32, AppError> {
    copies
        .iter()
        .copied()
        .find(|&id| i64::from(id) == copy_id)
        .ok_or(AppError::ResourceNotFound {
            resource: "Copy",
            id: copy_id,
        })
}

/// Room for " 99999" within the 255 characters of the column
const SAVE_BASE_MAX_CHARS: usize = 250;

/// "SAVE Jazz shelf (2026-10-29)", cut to leave room for a number
pub(crate) fn save_base_name(name: &str, day: &str) -> String {
    format!("SAVE {name} ({day})")
        .chars()
        .take(SAVE_BASE_MAX_CHARS)
        .collect()
}

/// The base, or "base 2", "base 3"... while the owner already has the name
pub(crate) fn free_name(base: String, taken: &[String]) -> String {
    let mut name = base.clone();
    let mut number = 1;
    while taken.contains(&name) {
        number += 1;
        name = format!("{base} {number}");
    }
    name
}

fn duplicate_name(name: &str) -> AppError {
    AppError::Duplicate {
        field: "Collection name",
        value: name.to_owned(),
    }
}

/// The validator of the model: the name stripped, and a ValueError (a bare 500) for None or a
/// blank name
pub(crate) fn model_name(name: Option<String>) -> Result<String, AppError> {
    match name.as_deref().map(python_strip) {
        Some(stripped) if !stripped.is_empty() => Ok(stripped.to_owned()),
        _ => Err(AppError::unexpected(std::io::Error::other(
            "Collection name cannot be empty",
        ))),
    }
}

/// An id the integer columns cannot hold fails when asyncpg encodes it: a bare 500
fn table_int(id: i64) -> Result<i32, AppError> {
    i32::try_from(id).map_err(AppError::unexpected)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_save_is_named_after_the_collection_and_the_day() {
        assert_eq!(
            save_base_name("Jazz shelf", "2026-10-29"),
            "SAVE Jazz shelf (2026-10-29)"
        );
        let long = "é".repeat(255);
        assert_eq!(save_base_name(&long, "2026-10-29").chars().count(), 250);
    }

    #[test]
    fn a_taken_name_gets_the_first_free_number() {
        let base = "SAVE A (2026-10-29)".to_owned();
        assert_eq!(free_name(base.clone(), &[]), base);
        let taken = vec![
            base.clone(),
            format!("{base} 2"),
            format!("{base} 4"),
            format!("{base}x"),
        ];
        assert_eq!(free_name(base.clone(), &taken), format!("{base} 3"));
    }

    #[test]
    fn the_model_strips_the_name_and_refuses_it_blank() {
        assert_eq!(
            model_name(Some(" Jazz ".to_owned())).ok(),
            Some("Jazz".to_owned())
        );
        assert!(model_name(Some("   ".to_owned())).is_err());
        assert!(model_name(None).is_err());
    }
}
