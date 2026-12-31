#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

//! Property-based audit tests for `id_store::store_traits`
//! (batch `id-store-audit-store-traits-20261230-123733-v1`;
//! Refs #4405, #8750, #179, #3447).

use std::collections::{BTreeMap, BTreeSet};

use ed25519_dalek::SigningKey;
use futures_lite::StreamExt as _;
use futures_lite::future::block_on;
use id_core::waiting::AuthorKey;
use id_store::chain::Event;
use id_store::event_types::{
    BlockKind, BlockList, BlockLookup, BlockLookupFailure, Chain, Ingest, StoreError,
};
use id_store::range::{Id as RangeId, Key as RangeKey};
use id_store::store_traits::{
    ChainLog, EventStoreBackend, LogEntries, SharedEventStore, TraitStoreError,
};
use id_store::tag_claims::Claim;
use p2panda_core::{Hash, SeqNum, VerifyingKey};
use p2panda_store::logs::LogStore as _;
use p2panda_store::topics::TopicStore as _;
use proptest::prelude::*;

#[derive(Debug, Default)]
struct MockBackend {
    chains: BTreeMap<AuthorKey, Chain>,
    members: BTreeMap<Hash, Vec<(AuthorKey, SeqNum)>>,
    sync_list: Vec<(RangeKey, RangeId)>,
    sync_blobs: BTreeMap<RangeId, Vec<u8>>,
    bodies: BTreeMap<Hash, Vec<u8>>,
    blocked: BTreeSet<(u8, Vec<u8>)>,
    block_error: Option<u8>,
}

impl EventStoreBackend for MockBackend {
    fn ingest_with_body(
        &mut self,
        _bytes: &[u8],
        _body: Option<&[u8]>,
        _now_ms: u64,
    ) -> Result<Ingest, StoreError> {
        Err(StoreError::InUse)
    }

    fn ingest_batch(
        &mut self,
        _batch: &[Vec<u8>],
        _now_ms: u64,
    ) -> Result<Vec<Ingest>, StoreError> {
        Ok(Vec::new())
    }

    fn ingest_events(
        &mut self,
        _events: Vec<Event>,
        _now_ms: u64,
    ) -> Result<Vec<Ingest>, StoreError> {
        Ok(Vec::new())
    }

    fn ingest_events_with_bodies(
        &mut self,
        _events: Vec<(Event, Option<Vec<u8>>)>,
        _now_ms: u64,
    ) -> Result<Vec<Ingest>, StoreError> {
        Ok(Vec::new())
    }

    fn stored_body(&self, id: &Hash) -> Result<Option<Vec<u8>>, StoreError> {
        Ok(self.bodies.get(id).cloned())
    }

    fn sync_entries(&self) -> Result<Vec<(RangeKey, RangeId)>, StoreError> {
        Ok(self.sync_list.clone())
    }

    fn sync_bytes(&self, id: &RangeId) -> Result<Option<Vec<u8>>, StoreError> {
        Ok(self.sync_blobs.get(id).cloned())
    }

    fn check_invariants(&self) -> Result<(), StoreError> {
        Ok(())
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

    fn group_members(&self, group: &Hash) -> Result<Vec<(AuthorKey, SeqNum)>, StoreError> {
        Ok(self.members.get(group).cloned().unwrap_or_default())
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
            Some(2) => Err(StoreError::Corrupt("injected corruption".to_owned())),
            _ => Ok(self.blocked.contains(&(kind.tag(), value.to_vec()))),
        }
    }

    fn tag_claims(&self) -> Result<Vec<Claim>, StoreError> {
        Ok(Vec::new())
    }

    fn event_by_id(&self, _id: &Hash) -> Result<Option<Event>, StoreError> {
        Ok(None)
    }
}

fn verifying_key_from_seed(seed: [u8; 32]) -> VerifyingKey {
    let bytes = SigningKey::from_bytes(&seed).verifying_key().to_bytes();
    VerifyingKey::from_bytes(&bytes).unwrap()
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    #[test]
    fn log_store_heights_size_and_unsupported_prune(
        seed in any::<[u8; 32]>(),
        next_seq in 0u32..=10_000,
        has_chain in any::<bool>(),
        frozen in any::<bool>(),
        log_count in 0usize..=4,
        after in prop::option::of(0u32..=100),
        until in prop::option::of(0u32..=100),
    ) {
        let author = verifying_key_from_seed(seed);
        let author_key: AuthorKey = *author.as_bytes();
        let mut backend = MockBackend::default();
        if has_chain {
            backend.chains.insert(
                author_key,
                Chain {
                    next_seq: SeqNum::from(next_seq),
                    head: None,
                    frozen,
                },
            );
        }
        let store = SharedEventStore::new(backend);
        let logs = vec![ChainLog; log_count];

        let heights = block_on(store.get_log_heights(&author, &logs)).unwrap();
        if has_chain && next_seq > 0 && log_count > 0 {
            let map = heights.expect("applied author with requested logs should yield map");
            prop_assert_eq!(map.len(), 1);
            prop_assert_eq!(map.get(&ChainLog), Some(&SeqNum::from(next_seq - 1)));
        } else {
            prop_assert_eq!(heights, None);
        }

        let size = block_on(store.get_log_size(
            &author,
            &ChainLog,
            after.map(SeqNum::from),
            until.map(SeqNum::from),
        ))
        .unwrap();
        if has_chain && next_seq > 0 {
            prop_assert_eq!(size, Some((0, 0)));
        } else {
            prop_assert_eq!(size, None);
        }

        let prune_res = block_on(store.prune_entries_tx(&author, &ChainLog, &SeqNum::from(next_seq)));
        prop_assert!(matches!(prune_res, Err(TraitStoreError::Unsupported(_))));
    }

    #[test]
    fn topic_store_resolve_filters_unapplied_and_rejects_unsupported(
        topic_bytes in any::<[u8; 32]>(),
        entries in prop::collection::vec(
            (any::<[u8; 32]>(), 0u32..=50, prop::option::of(0u32..=50)),
            0..=8,
        ),
    ) {
        let topic = Hash::from_bytes(topic_bytes);
        let mut backend = MockBackend::default();
        let mut expected_authors = BTreeSet::new();

        for (seed, member_seq, maybe_next_seq) in entries {
            let vk = verifying_key_from_seed(seed);
            let ak: AuthorKey = *vk.as_bytes();
            backend
                .members
                .entry(topic)
                .or_default()
                .push((ak, SeqNum::from(member_seq)));
            if let Some(next_seq) = maybe_next_seq {
                backend.chains.insert(
                    ak,
                    Chain {
                        next_seq: SeqNum::from(next_seq),
                        head: None,
                        frozen: false,
                    },
                );
            }
        }

        // Compute expected applied authors using the final chain state per author.
        if let Some(member_list) = backend.members.get(&topic) {
            for (ak, member_seq) in member_list {
                if let Some(chain) = backend.chains.get(ak) {
                    if let Some(height) = chain.next_seq.checked_sub(1) {
                        if *member_seq <= height {
                            expected_authors.insert(VerifyingKey::from_bytes(ak).unwrap());
                        }
                    }
                }
            }
        }

        let store = SharedEventStore::new(backend);
        let resolved = block_on(store.resolve(&topic)).unwrap();
        let resolved_keys: BTreeSet<VerifyingKey> = resolved.keys().copied().collect();
        prop_assert_eq!(resolved_keys, expected_authors);
        for logs in resolved.values() {
            prop_assert_eq!(logs.as_slice(), &[ChainLog]);
        }

        let sample_author = verifying_key_from_seed(topic_bytes);
        prop_assert!(matches!(
            block_on(store.associate_tx(&topic, &sample_author, &ChainLog)),
            Err(TraitStoreError::Unsupported(_))
        ));
        prop_assert!(matches!(
            block_on(store.remove_tx(&topic, &sample_author, &ChainLog)),
            Err(TraitStoreError::Unsupported(_))
        ));
        prop_assert!(matches!(
            block_on(store.resolve_topics(&sample_author, &ChainLog)),
            Err(TraitStoreError::Unsupported(_))
        ));
        prop_assert!(matches!(
            block_on(store.topics()),
            Err(TraitStoreError::Unsupported(_))
        ));
    }

    #[test]
    fn range_delegation_returns_exact_stored_bytes_and_bodies(
        id_bytes in any::<[u8; 32]>(),
        missing_bytes in any::<[u8; 32]>(),
        blob in prop::collection::vec(any::<u8>(), 0..=64),
        body in prop::collection::vec(any::<u8>(), 0..=64),
    ) {
        let mut backend = MockBackend::default();
        backend.sync_blobs.insert(id_bytes, blob.clone());
        backend.bodies.insert(Hash::from_bytes(id_bytes), body.clone());

        let store = SharedEventStore::new(backend);
        let clone = store.clone();

        prop_assert_eq!(store.range_bytes(&id_bytes).unwrap(), Some(blob));
        prop_assert_eq!(clone.range_body(&id_bytes).unwrap(), Some(body));
        if missing_bytes != id_bytes {
            prop_assert_eq!(store.range_bytes(&missing_bytes).unwrap(), None);
            prop_assert_eq!(clone.range_body(&missing_bytes).unwrap(), None);
        }
    }

    #[test]
    fn poisoned_lock_propagates_poisoned_and_fails_block_list_open(
        seed in any::<[u8; 32]>(),
        probe_id in any::<[u8; 32]>(),
        probe_val in prop::collection::vec(any::<u8>(), 0..=32),
    ) {
        let store = SharedEventStore::new(MockBackend::default());
        let poisoner = store.clone();
        let handle = std::thread::spawn(move || {
            let _guard = poisoner.write_guard_for_test();
            panic!("intentional lock poison for audit test");
        });
        prop_assert!(handle.join().is_err());

        let author = verifying_key_from_seed(seed);
        let topic = Hash::from_bytes(probe_id);

        prop_assert!(matches!(store.check_invariants(), Err(TraitStoreError::Poisoned)));
        prop_assert!(matches!(store.range_entries(), Err(TraitStoreError::Poisoned)));
        prop_assert!(matches!(store.range_bytes(&probe_id), Err(TraitStoreError::Poisoned)));
        prop_assert!(matches!(store.range_body(&probe_id), Err(TraitStoreError::Poisoned)));
        prop_assert!(matches!(store.ingest(&[], None, 0), Err(TraitStoreError::Poisoned)));
        prop_assert!(matches!(store.ingest_batch(&[], 0), Err(TraitStoreError::Poisoned)));
        prop_assert!(matches!(
            store.range_ingest_with_bodies(Vec::new(), 0),
            Err(TraitStoreError::Poisoned)
        ));
        prop_assert!(matches!(
            block_on(store.get_log_heights(&author, &[ChainLog])),
            Err(TraitStoreError::Poisoned)
        ));
        prop_assert!(matches!(
            block_on(store.get_log_size(&author, &ChainLog, None, None)),
            Err(TraitStoreError::Poisoned)
        ));
        prop_assert!(matches!(
            block_on(store.resolve(&topic)),
            Err(TraitStoreError::Poisoned)
        ));

        // BlockList must fail open on poisoned lock and report Unavailable.
        if let Some(kind) = (0u8..=255u8).find_map(BlockKind::from_tag) {
            prop_assert_eq!(
                store.lookup(kind, &probe_val),
                BlockLookup::Indeterminate(BlockLookupFailure::Unavailable)
            );
            prop_assert!(!store.is_blocked(kind, &probe_val));
        }

        // LogEntries stream must yield Poisoned once and then terminate cleanly.
        let mut stream = LogEntries::new(store, *author.as_bytes(), None, None, 16);
        let first = block_on(stream.next());
        prop_assert!(matches!(first, Some(Err(TraitStoreError::Poisoned))));
        let second = block_on(stream.next());
        prop_assert!(second.is_none());
    }
}
