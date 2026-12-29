//! Property-based tests for `id_store::store_traits` (`ChainLog`,
//! `SharedEventStore`, `EventStoreBackend` delegation, and `TraitStoreError`).

use std::collections::BTreeMap;

use id_core::waiting::AuthorKey;
use id_store::chain::Event;
use id_store::event_types::{BlockKind, Chain, Ingest, StoreError};
use id_store::range::{Id as RangeId, Key as RangeKey};
use id_store::store_traits::{ChainLog, EventStoreBackend, SharedEventStore, TraitStoreError};
use id_store::tag_claims::Claim;
use p2panda_core::{Hash, SeqNum};
use proptest::prelude::*;

fn range_key(key_val: u64) -> RangeKey {
    let mut key = [0u8; 72];
    key[32..40].copy_from_slice(&key_val.to_be_bytes());
    key
}

#[derive(Debug, Default)]
struct MockBackend {
    sync_map: BTreeMap<RangeId, (RangeKey, Vec<u8>)>,
    bodies: BTreeMap<Hash, Vec<u8>>,
    ingested_batches: usize,
    fail_invariants: bool,
}

impl EventStoreBackend for MockBackend {
    fn ingest_with_body(
        &mut self,
        _bytes: &[u8],
        body: Option<&[u8]>,
        _now_ms: u64,
    ) -> Result<Ingest, StoreError> {
        if let Some(b) = body {
            let h = Hash::digest(b);
            self.bodies.insert(h, b.to_vec());
            return Ok(Ingest::Duplicate { id: h });
        }
        Ok(Ingest::Duplicate {
            id: Hash::digest(b""),
        })
    }

    fn ingest_batch(&mut self, batch: &[Vec<u8>], _now_ms: u64) -> Result<Vec<Ingest>, StoreError> {
        self.ingested_batches += 1;
        Ok(batch
            .iter()
            .map(|bytes| Ingest::Duplicate {
                id: Hash::digest(bytes),
            })
            .collect())
    }

    fn ingest_events(
        &mut self,
        events: Vec<Event>,
        _now_ms: u64,
    ) -> Result<Vec<Ingest>, StoreError> {
        Ok(events
            .iter()
            .map(|event| Ingest::Duplicate { id: event.id })
            .collect())
    }

    fn ingest_events_with_bodies(
        &mut self,
        events: Vec<(Event, Option<Vec<u8>>)>,
        _now_ms: u64,
    ) -> Result<Vec<Ingest>, StoreError> {
        Ok(events
            .iter()
            .map(|(event, _)| Ingest::Duplicate { id: event.id })
            .collect())
    }

    fn stored_body(&self, id: &Hash) -> Result<Option<Vec<u8>>, StoreError> {
        Ok(self.bodies.get(id).cloned())
    }

    fn sync_entries(&self) -> Result<Vec<(RangeKey, RangeId)>, StoreError> {
        Ok(self
            .sync_map
            .iter()
            .map(|(id, (k, _))| (*k, *id))
            .collect())
    }

    fn sync_bytes(&self, id: &RangeId) -> Result<Option<Vec<u8>>, StoreError> {
        Ok(self.sync_map.get(id).map(|(_, b)| b.clone()))
    }

    fn check_invariants(&self) -> Result<(), StoreError> {
        if self.fail_invariants {
            Err(StoreError::Storage(redb::StorageError::Corrupted("injected invariant failure".to_owned())))
        } else {
            Ok(())
        }
    }

    fn event(&self, _author: &AuthorKey, _seq: SeqNum) -> Result<Option<Event>, StoreError> {
        Ok(None)
    }

    fn applied_events(
        &self,
        _author: &AuthorKey,
        _after: Option<SeqNum>,
        _until: Option<SeqNum>,
        _limit: usize,
    ) -> Result<Vec<Event>, StoreError> {
        Ok(Vec::new())
    }

    fn group_members(&self, _group: &Hash) -> Result<Vec<(AuthorKey, SeqNum)>, StoreError> {
        Ok(Vec::new())
    }

    fn chain(&self, _author: &AuthorKey) -> Result<Option<Chain>, StoreError> {
        Ok(None)
    }

    fn is_blocked_at(
        &self,
        _kind: BlockKind,
        _value: &[u8],
        _now_ms: u64,
    ) -> Result<bool, StoreError> {
        Ok(false)
    }

    fn tag_claims(&self) -> Result<Vec<Claim>, StoreError> {
        Ok(Vec::new())
    }

    fn event_by_id(&self, _id: &Hash) -> Result<Option<Event>, StoreError> {
        Ok(None)
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    /// `SharedEventStore` clones must share the same underlying backend lock,
    /// delegating `range_entries`, `range_bytes`, `range_body`, `ingest_batch`,
    /// and `check_invariants` accurately.
    #[test]
    fn prop_shared_event_store_clones_and_range_delegation(
        entries in proptest::collection::vec(
            (any::<[u8; 32]>(), any::<u64>(), proptest::collection::vec(any::<u8>(), 0..=32)),
            0..=16
        ),
        body_payload in proptest::collection::vec(any::<u8>(), 1..=32),
        batch_len in 0_usize..=10,
        fail_inv in any::<bool>(),
    ) {
        let store = SharedEventStore::new(MockBackend::default());
        let clone_handle = store.clone();

        let mut expected_map: BTreeMap<RangeId, (RangeKey, Vec<u8>)> = BTreeMap::new();
        let write_res = store.write(|backend| {
            backend.fail_invariants = fail_inv;
            for (id_bytes, key_val, payload) in &entries {
                backend
                    .sync_map
                    .insert(*id_bytes, (range_key(*key_val), payload.clone()));
                expected_map.insert(*id_bytes, (range_key(*key_val), payload.clone()));
            }
            Ok(())
        });
        prop_assert!(write_res.is_ok());

        let Ok(got_entries) = clone_handle.range_entries() else {
            return Err(TestCaseError::fail("range_entries failed"));
        };
        let expected_pairs: Vec<(RangeKey, RangeId)> =
            expected_map.iter().map(|(id, (k, _))| (*k, *id)).collect();
        prop_assert_eq!(got_entries, expected_pairs);

        for (id, (_, payload)) in &expected_map {
            let Ok(got_bytes) = clone_handle.range_bytes(id) else {
                return Err(TestCaseError::fail("range_bytes failed"));
            };
            prop_assert_eq!(got_bytes.as_ref(), Some(payload));
        }

        // Ingest with body through one handle and read body through the clone.
        let body_hash = Hash::digest(&body_payload);
        let Ok(_) = store.ingest(b"hdr", Some(&body_payload), 1_000) else {
            return Err(TestCaseError::fail("ingest failed"));
        };
        let Ok(got_body) = clone_handle.range_body(body_hash.as_bytes()) else {
            return Err(TestCaseError::fail("range_body failed"));
        };
        prop_assert_eq!(got_body, Some(body_payload));

        let batch: Vec<Vec<u8>> = (0..batch_len).map(|i| vec![(i & 0xff) as u8]).collect();
        let Ok(outcomes) = clone_handle.ingest_batch(&batch, 2_000) else {
            return Err(TestCaseError::fail("ingest_batch failed"));
        };
        prop_assert_eq!(outcomes.len(), batch_len);

        let inv = clone_handle.check_invariants();
        if fail_inv {
            prop_assert!(matches!(inv, Err(TraitStoreError::Store(_))));
        } else {
            prop_assert!(inv.is_ok());
        }
    }

    /// `ChainLog` must round-trip through JSON serialization cleanly and preserve
    /// total-order reflexivity.
    #[test]
    fn prop_chain_log_serde_roundtrip(_dummy in any::<u8>()) {
        let log = ChainLog;
        let Ok(encoded) = serde_json::to_string(&log) else {
            return Err(TestCaseError::fail("ChainLog serialize failed"));
        };
        let Ok(decoded) = serde_json::from_str::<ChainLog>(&encoded) else {
            return Err(TestCaseError::fail("ChainLog deserialize failed"));
        };
        prop_assert_eq!(decoded, log);
        prop_assert_eq!(decoded.cmp(&log), std::cmp::Ordering::Equal);
    }
}
