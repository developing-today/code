//! First durable receipt times (#7612 slice 2).
//!
//! The graph navigation projection orders events by when this store first
//! durably received them, but ingest never persisted that clock reading:
//! the ingest `now_ms` was spent on waiting-pool expiry and then dropped.
//! This module persists it. Every event the store accepts, holds, or forks
//! on — every outcome except a refusal — records the ingest call's `now_ms`
//! under its signed event ID in the `first_receipts` table, in the same
//! transaction that decides the event, so the row and the decision commit
//! or abort together.
//!
//! First means first: a row is written only when none exists, so a
//! duplicate ingest, a replay, or a reopen-and-reingest never moves an
//! event's receipt time. A store created before the table existed gains
//! rows only for events ingested after the upgrade; its older events are
//! the legacy cohort, defined to have no receipt (see
//! [`FirstReceipts::order_key`] for how the cohort orders).
//!
//! [`EventStore::first_receipts`] is the snapshot resolver the graph
//! projection reads: it resolves a set of event IDs to their receipt
//! times in one read transaction, and the returned [`FirstReceipts`]
//! value orders IDs without touching the store again.

use std::collections::BTreeMap;

use p2panda_core::Hash;

use id_store::event_rows::RowWrite;

use super::{EventStore, EventStoreStorage, StoreError};

/// The store table holding first receipt times, by event ID. The value is
/// the receipt clock reading as eight big-endian bytes (`u64` milliseconds).
pub(crate) const FIRST_RECEIPTS_TABLE: &str = "first_receipts";

/// Records `now_ms` as the first durable receipt of `id`, unless a receipt
/// is already recorded. Returns whether a row was written.
///
/// # Errors
///
/// Returns a store error if the read or write fails.
pub(crate) fn record_first_receipt(
    rows: &mut dyn RowWrite,
    id: &Hash,
    now_ms: u64,
) -> Result<bool, StoreError> {
    if rows.get(FIRST_RECEIPTS_TABLE, id.as_bytes())?.is_some() {
        return Ok(false);
    }
    rows.put(FIRST_RECEIPTS_TABLE, id.as_bytes(), &now_ms.to_be_bytes())?;
    Ok(true)
}

/// Decodes one stored receipt row.
///
/// # Errors
///
/// Returns [`StoreError::Corrupt`] if the row is not eight bytes.
fn decode_first_receipt(id: &Hash, row: &[u8]) -> Result<u64, StoreError> {
    let bytes: [u8; 8] = row.try_into().map_err(|_| {
        StoreError::Corrupt(format!(
            "the first receipt of {} is {} bytes, not 8",
            id.to_hex(),
            row.len()
        ))
    })?;
    Ok(u64::from_be_bytes(bytes))
}

/// A resolved snapshot of first receipt times, as the graph projection
/// consumes it: the receipt clock reading of each resolved event ID, and
/// no row for the rest. An ID with no entry is either unknown to the store
/// or part of the legacy cohort (stored before receipts were recorded);
/// the projection cannot tell the two apart, and does not need to: both
/// order by event ID under [`FirstReceipts::order_key`].
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FirstReceipts {
    receipts: BTreeMap<Hash, u64>,
}

impl FirstReceipts {
    /// The first receipt time of `id`, when one is recorded.
    #[must_use]
    pub fn get(&self, id: &Hash) -> Option<u64> {
        self.receipts.get(id).copied()
    }

    /// How many of the resolved IDs carry a receipt.
    #[must_use]
    pub fn len(&self) -> usize {
        self.receipts.len()
    }

    /// Whether no resolved ID carries a receipt.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.receipts.is_empty()
    }

    /// The graph-projection order key of `id`: events with a receipt sort
    /// by `(receipt time, event ID)`; the legacy cohort — events with no
    /// recorded receipt — sorts after every timestamped event, by event ID
    /// among themselves. The key is total over all IDs, so a projection
    /// mixing both cohorts still orders deterministically.
    #[must_use]
    pub fn order_key(&self, id: &Hash) -> (bool, u64, Hash) {
        match self.get(id) {
            Some(now_ms) => (false, now_ms, *id),
            None => (true, 0, *id),
        }
    }

    /// `ids` in graph-projection order (see [`FirstReceipts::order_key`]).
    #[must_use]
    pub fn ordered(&self, ids: &[Hash]) -> Vec<Hash> {
        let mut ordered = ids.to_vec();
        ordered.sort_by(|a, b| self.order_key(a).cmp(&self.order_key(b)));
        ordered.dedup();
        ordered
    }
}

impl<B: EventStoreStorage> EventStore<B> {
    /// The first durable receipt time of the event `id`: the `now_ms` of
    /// the ingest call that first stored, held, or forked on it. `None`
    /// when the store holds no receipt for it — the event is unknown here,
    /// or it belongs to the legacy cohort stored before receipts were
    /// recorded (#7612 slice 2).
    ///
    /// # Errors
    ///
    /// Returns a store error if the read fails, or [`StoreError::Corrupt`]
    /// if the stored row is malformed.
    pub fn first_receipt(&self, id: &Hash) -> Result<Option<u64>, StoreError> {
        self.db.with_read(|rows| {
            let Some(row) = rows.get(FIRST_RECEIPTS_TABLE, id.as_bytes())? else {
                return Ok(None);
            };
            decode_first_receipt(id, &row).map(Some)
        })
    }

    /// Resolves the first receipt times of `ids` in one read snapshot, for
    /// the graph projection (#7612 slice 2). IDs with no recorded receipt
    /// are absent from the result (see [`FirstReceipts`]).
    ///
    /// # Errors
    ///
    /// Returns a store error if the read fails, or [`StoreError::Corrupt`]
    /// if a stored row is malformed.
    pub fn first_receipts(&self, ids: &[Hash]) -> Result<FirstReceipts, StoreError> {
        self.db.with_read(|rows| {
            let mut receipts = BTreeMap::new();
            for id in ids {
                if let Some(row) = rows.get(FIRST_RECEIPTS_TABLE, id.as_bytes())? {
                    receipts.insert(*id, decode_first_receipt(id, &row)?);
                }
            }
            Ok(FirstReceipts { receipts })
        })
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;
    use id_core::waiting::WaitingLimits;
    use id_store::chain::{ChainExt, Event, sign};
    use id_store::tag_claims::{SET_KIND, TagOp};
    use p2panda_core::SigningKey;

    fn open() -> (tempfile::TempDir, EventStore) {
        let dir = tempfile::tempdir().unwrap();
        let store = EventStore::open(dir.path(), WaitingLimits::default(), 0).unwrap();
        (dir, store)
    }

    fn ext(op: TagOp) -> ChainExt {
        ChainExt {
            kind: SET_KIND.to_owned(),
            group: None,
            after: Vec::new(),
            tag: Some(op),
            document: None,
            removes: None,
            note: None,
            link: None,
            checkpoint: None,
            rotation: None,
            chat: None,
            anchor: None,
            thread: None,
        }
    }

    /// One author's chain of tag `set` events, kept in order.
    struct Chain {
        key: SigningKey,
        seq: u32,
        last: Option<Hash>,
    }

    impl Chain {
        fn new(n: u8) -> Self {
            Self {
                key: SigningKey::from_bytes(&[n; 32]),
                seq: 0,
                last: None,
            }
        }

        fn set(&mut self, subject: Hash, name: &str) -> Event {
            let event = sign(
                &self.key,
                self.seq,
                self.last,
                None,
                ext(TagOp::Set {
                    subject,
                    name: name.to_owned(),
                    value: None,
                }),
            )
            .unwrap();
            self.seq += 1;
            self.last = Some(event.id);
            event
        }
    }

    fn subject() -> Hash {
        Hash::digest(b"first-receipts-test-subject")
    }

    #[test]
    fn test_first_receipt_is_the_ingest_clock_of_the_first_ingest() {
        // Oracle: the `now_ms` arguments handed to `ingest`, read back
        // through the public resolver.
        let (_dir, mut store) = open();
        let mut chain = Chain::new(7);
        let first = chain.set(subject(), "a");
        let second = chain.set(subject(), "b");
        store.ingest(&first.bytes, 1_000).unwrap();
        store.ingest(&second.bytes, 2_000).unwrap();
        assert_eq!(store.first_receipt(&first.id).unwrap(), Some(1_000));
        assert_eq!(store.first_receipt(&second.id).unwrap(), Some(2_000));
        // An event the store never received has no receipt.
        assert_eq!(store.first_receipt(&subject()).unwrap(), None);
    }

    #[test]
    fn test_duplicate_ingest_keeps_the_first_receipt() {
        // Oracle: the first ingest's `now_ms`, however often the event is
        // ingested again at later clocks.
        let (_dir, mut store) = open();
        let mut chain = Chain::new(7);
        let event = chain.set(subject(), "a");
        store.ingest(&event.bytes, 1_000).unwrap();
        let again = store.ingest(&event.bytes, 9_999).unwrap();
        assert!(matches!(
            again,
            crate::event_store::Ingest::Duplicate { .. }
        ));
        assert_eq!(store.first_receipt(&event.id).unwrap(), Some(1_000));
    }

    #[test]
    fn test_receipt_survives_reopen_and_reingest() {
        // Oracle: the receipt recorded before the reopen, read back from
        // the reopened store; a post-reopen re-ingest must not move it.
        let (dir, mut store) = open();
        let mut chain = Chain::new(7);
        let event = chain.set(subject(), "a");
        store.ingest(&event.bytes, 1_234).unwrap();
        drop(store);
        let mut reopened = EventStore::open(dir.path(), WaitingLimits::default(), 0).unwrap();
        assert_eq!(reopened.first_receipt(&event.id).unwrap(), Some(1_234));
        reopened.ingest(&event.bytes, 5_678).unwrap();
        assert_eq!(reopened.first_receipt(&event.id).unwrap(), Some(1_234));
    }

    #[test]
    fn test_snapshot_orders_by_receipt_then_id_with_legacy_cohort_last() {
        // Oracle: hand-computed order — earlier receipt first, receipt
        // ties broken by event ID, and the legacy event (ingested before
        // this store existed, simulated by resolving an ID with no row)
        // last, however its ID compares.
        let (_dir, mut store) = open();
        let mut chain = Chain::new(7);
        let late = chain.set(subject(), "late");
        let early = chain.set(subject(), "early");
        store.ingest(&late.bytes, 2_000).unwrap();
        store.ingest(&early.bytes, 1_000).unwrap();
        let legacy = Hash::digest(b"first-receipts-legacy-event");
        let snapshot = store.first_receipts(&[late.id, early.id, legacy]).unwrap();
        assert_eq!(snapshot.len(), 2);
        assert_eq!(snapshot.get(&legacy), None);
        assert_eq!(
            snapshot.ordered(&[legacy, late.id, early.id]),
            vec![early.id, late.id, legacy]
        );
    }
}
