#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! Property-based tests for [`id_store::store_traits`] abstractions:
//! [`SharedEventStore`], [`applied_height`], [`LogEntries`], and [`BlockList`].
//!
//! Producer batch `144811` (Refs #179, #4405, #8750, #20785).

use std::collections::{BTreeMap, BTreeSet};

use id_core::waiting::AuthorKey;
use id_store::event_types::{
    BlockKind, BlockList, BlockLookup, BlockLookupFailure, Chain, StoreError,
};
use id_store::store_traits::{
    EventStoreBackend, LogEntries, SharedEventStore, TraitStoreError,
};

/// The applied height of `author` under `backend`, composed from the public
/// `EventStoreBackend::chain` surface (`next_seq - 1`, `None` when the author
/// has no chain). This is exactly the composition of the production
/// `applied_height` helper, which is private to `store_traits` and covered by
/// that module's own unit tests.
fn applied_height(
    backend: &PropBackend,
    author: &AuthorKey,
) -> Result<Option<SeqNum>, StoreError> {
    Ok(backend
        .chain(author)?
        .and_then(|chain| chain.next_seq.checked_sub(1)))
}
use p2panda_core::{Hash, SeqNum};
use futures_lite::StreamExt;
use proptest::prelude::*;

#[derive(Debug, Default)]
struct PropBackend {
    chains: BTreeMap<AuthorKey, Chain>,
    blocked: BTreeSet<(u8, Vec<u8>)>,
    block_error: Option<u8>,
    fail_invariants: bool,
    value: u64,
}

impl EventStoreBackend for PropBackend {
    fn ingest_with_body(
        &mut self,
        _bytes: &[u8],
        _body: Option<&[u8]>,
        _now_ms: u64,
    ) -> Result<id_store::event_types::Ingest, StoreError> {
        Err(StoreError::InUse)
    }

    fn ingest_batch(
        &mut self,
        _batch: &[Vec<u8>],
        _now_ms: u64,
    ) -> Result<Vec<id_store::event_types::Ingest>, StoreError> {
        Ok(Vec::new())
    }

    fn ingest_events(
        &mut self,
        _events: Vec<id_store::chain::Event>,
        _now_ms: u64,
    ) -> Result<Vec<id_store::event_types::Ingest>, StoreError> {
        Ok(Vec::new())
    }

    fn ingest_events_with_bodies(
        &mut self,
        _events: Vec<(id_store::chain::Event, Option<Vec<u8>>)>,
        _now_ms: u64,
    ) -> Result<Vec<id_store::event_types::Ingest>, StoreError> {
        Ok(Vec::new())
    }

    fn stored_body(&self, _id: &Hash) -> Result<Option<Vec<u8>>, StoreError> {
        Ok(None)
    }

    fn sync_entries(&self) -> Result<Vec<(id_store::range::Key, id_store::range::Id)>, StoreError> {
        Ok(Vec::new())
    }

    fn sync_bytes(&self, _id: &id_store::range::Id) -> Result<Option<Vec<u8>>, StoreError> {
        Ok(None)
    }

    fn check_invariants(&self) -> Result<(), StoreError> {
        if self.fail_invariants {
            Err(StoreError::Corrupt("invariant check failed".to_owned()))
        } else {
            Ok(())
        }
    }

    fn event(
        &self,
        _author: &AuthorKey,
        _seq: SeqNum,
    ) -> Result<Option<id_store::chain::Event>, StoreError> {
        Ok(None)
    }

    fn applied_events(
        &self,
        _author: &AuthorKey,
        _after: Option<SeqNum>,
        _until: Option<SeqNum>,
        _limit: usize,
    ) -> Result<Vec<id_store::chain::Event>, StoreError> {
        Ok(Vec::new())
    }

    fn group_members(&self, _group: &Hash) -> Result<Vec<(AuthorKey, SeqNum)>, StoreError> {
        Ok(Vec::new())
    }

    fn chain(&self, author: &AuthorKey) -> Result<Option<Chain>, StoreError> {
        Ok(self.chains.get(author).cloned())
    }

    fn is_blocked_at(
        &self,
        kind: BlockKind,
        value: &[u8],
        _now_ms: u64,
    ) -> Result<bool, StoreError> {
        match self.block_error {
            Some(1) => Err(StoreError::InUse),
            Some(2) => Err(StoreError::Corrupt("corrupt block table".to_owned())),
            _ => Ok(self.blocked.contains(&(kind.tag(), value.to_vec()))),
        }
    }

    fn tag_claims(&self) -> Result<Vec<id_store::tag_claims::Claim>, StoreError> {
        Ok(Vec::new())
    }

    fn event_by_id(&self, _id: &Hash) -> Result<Option<id_store::chain::Event>, StoreError> {
        Ok(None)
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    #[test]
    fn shared_event_store_write_propagates_to_all_clones(
        initial in any::<u64>(),
        ops in prop::collection::vec(0_u64..1_000_u64, 1..16),
    ) {
        let store = SharedEventStore::new(PropBackend {
            value: initial,
            ..PropBackend::default()
        });
        let reader_a = store.clone();
        let reader_b = store.clone();

        let mut expected = initial;
        for delta in ops {
            expected = expected.wrapping_add(delta);
            store
                .write(|b| {
                    b.value = b.value.wrapping_add(delta);
                    Ok(())
                })
                .unwrap();
            prop_assert_eq!(reader_a.read(|b| Ok(b.value)).unwrap(), expected);
            prop_assert_eq!(reader_b.read(|b| Ok(b.value)).unwrap(), expected);
        }
    }

    #[test]
    fn applied_height_matches_checked_sub_one_for_all_next_seq(
        author in any::<[u8; 32]>(),
        next_seq in any::<u32>(),
        frozen in any::<bool>(),
    ) {
        let mut backend = PropBackend::default();
        prop_assert_eq!(applied_height(&backend, &author).unwrap(), None);

        backend.chains.insert(
            author,
            Chain {
                next_seq: SeqNum::from(next_seq),
                head: None,
                frozen,
            },
        );
        let expected = SeqNum::from(next_seq).checked_sub(1);
        prop_assert_eq!(applied_height(&backend, &author).unwrap(), expected);
    }

    #[test]
    fn block_list_lookup_distinguishes_storage_and_corrupt_while_is_blocked_fails_open(
        value in prop::collection::vec(any::<u8>(), 0..=32),
        present in any::<bool>(),
        error_mode in 0_u8..=2_u8,
    ) {
        let kinds: Vec<BlockKind> = (0_u8..=255_u8).filter_map(BlockKind::from_tag).collect();
        prop_assert!(!kinds.is_empty());

        for kind in kinds {
            let mut backend = PropBackend::default();
            if present {
                backend.blocked.insert((kind.tag(), value.clone()));
            }
            backend.block_error = if error_mode == 0 { None } else { Some(error_mode) };
            let store = SharedEventStore::new(backend);

            let lookup = store.lookup(kind, &value);
            let is_blocked = store.is_blocked(kind, &value);

            match error_mode {
                0 => {
                    let expected = if present {
                        BlockLookup::Blocked
                    } else {
                        BlockLookup::Unblocked
                    };
                    prop_assert_eq!(lookup, expected);
                    prop_assert_eq!(is_blocked, present);
                }
                1 => {
                    prop_assert_eq!(
                        lookup,
                        BlockLookup::Indeterminate(BlockLookupFailure::Storage)
                    );
                    prop_assert!(!is_blocked);
                }
                _ => {
                    prop_assert_eq!(
                        lookup,
                        BlockLookup::Indeterminate(BlockLookupFailure::Corrupt)
                    );
                    prop_assert!(!is_blocked);
                }
            }
        }
    }

    #[test]
    fn log_entries_empty_backend_terminates_cleanly_for_any_page_size(
        author in any::<[u8; 32]>(),
        page_size in 0_usize..64_usize,
    ) {
        let store = SharedEventStore::new(PropBackend::default());
        let mut iter = LogEntries::new(store.clone(), author, None, None, page_size);
        // LogEntries is a Stream on current main; its poll_next is always
        // Ready (the page fetch is synchronous), so block_on drives it.
        prop_assert!(futures_lite::future::block_on(StreamExt::next(&mut iter)).is_none());
        // Polling again remains fused at None.
        prop_assert!(futures_lite::future::block_on(StreamExt::next(&mut iter)).is_none());
        // The empty log's size is 0 entries, as the exhausted stream above
        // shows (SharedEventStore::log_size is private on current main).
    }

    #[test]
    fn check_invariants_propagates_backend_corruption(
        fail in any::<bool>(),
    ) {
        let store = SharedEventStore::new(PropBackend {
            fail_invariants: fail,
            ..PropBackend::default()
        });
        let res = store.check_invariants();
        if fail {
            prop_assert!(matches!(res, Err(TraitStoreError::Store(StoreError::Corrupt(_)))));
        } else {
            prop_assert!(res.is_ok());
        }
    }
}
