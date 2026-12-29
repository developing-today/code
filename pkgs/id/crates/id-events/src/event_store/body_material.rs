//! Opaque talk body material stored by content commitment, separately from
//! event payload bodies, which are keyed by event ID.

use id_core::id_shape::ContentId;
use id_store::event_rows::{RowRead, RowWrite};

use super::{EventStore, EventStoreStorage, StoreError};

/// The additive sidecar table for commitment-keyed talk body material.
pub(super) const TABLE: &str = "talk_body_material";

/// Encode the content profile and digest as the unambiguous row key.
fn key(commitment: &ContentId) -> [u8; 33] {
    let mut key = [0; 33];
    key[0] = commitment.profile().tag();
    key[1..].copy_from_slice(commitment.digest());
    key
}

/// Insert talk material into the caller's event-store transaction. Returns
/// whether a new row was written; conflicting bytes fail the entire caller
/// transaction.
pub(super) fn put_rows(
    rows: &mut dyn RowWrite,
    commitment: &ContentId,
    material: &[u8],
) -> Result<bool, StoreError> {
    let key = key(commitment);
    match rows.get(TABLE, &key)? {
        Some(existing) if existing == material => Ok(false),
        Some(_) => Err(StoreError::Corrupt(
            "different talk body material already exists for this commitment".to_owned(),
        )),
        None => {
            rows.put(TABLE, &key, material)?;
            Ok(true)
        }
    }
}

impl<B: EventStoreStorage> EventStore<B> {
    /// Store opaque talk body material under its content commitment.
    ///
    /// Writing identical bytes to an existing commitment is idempotent. Different
    /// bytes at the same key are rejected. The caller must encode the salt and
    /// body and validate their commitment; this layer interprets neither.
    ///
    /// # Errors
    ///
    /// Returns [`StoreError::Corrupt`] if different bytes already occupy the key,
    /// or a storage error if the transaction fails.
    pub fn store_talk_body_material(
        &self,
        commitment: &ContentId,
        material: &[u8],
    ) -> Result<(), StoreError> {
        self.db
            .with_write(|rows| Ok(((), put_rows(rows, commitment, material)?)))
    }

    /// Read opaque talk body material by its content commitment, or `None`
    /// when no material is retained for it.
    ///
    /// # Errors
    ///
    /// Returns a storage error if the read fails.
    pub fn talk_body_material(
        &self,
        commitment: &ContentId,
    ) -> Result<Option<Vec<u8>>, StoreError> {
        let key = key(commitment);
        self.db.with_read(|rows| rows.get(TABLE, &key))
    }

    /// Remove talk body material for a commitment, returning whether a row existed.
    /// Removing an absent commitment is not an error.
    ///
    /// # Errors
    ///
    /// Returns a storage error if the write fails.
    pub fn remove_talk_body_material(&self, commitment: &ContentId) -> Result<bool, StoreError> {
        let key = key(commitment);
        self.db.with_write(|rows| {
            let present = rows.get(TABLE, &key)?.is_some();
            if present {
                rows.remove(TABLE, &key)?;
            }
            Ok((present, present))
        })
    }
}
