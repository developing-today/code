//! Pass 5 Batch 19 (`204344`) property-based audit tests for `id_store::store_traits`.
//!
//! Covers `SharedEventStore`, `EventStoreBackend` delegation, `BlockList` fail-open
//! and error-classification contracts, `LogStore` height/size/unsupported invariants,
//! `TopicStore::resolve` applied-height filtering, and `LogEntries` empty-log termination.

use std::collections::{BTreeMap, BTreeSet};

use ed25519_dalek::SigningKey;
use futures_lite::{StreamExt, future::block_on};
use id_core::waiting::AuthorKey;
use id_store::chain::Event;
use id_store::event_types::{
    BlockKind, BlockList, BlockLookup, BlockLookupFailure, Chain, Ingest, StoreError,
};
use id_store::range::{Id as RangeId, Key as RangeKey};
use id_store::store_traits::{ChainLog, EventStoreBackend, SharedEventStore, TraitStoreError};
use id_store::tag_claims::Claim;
use p2panda_core::{Hash, SeqNum, VerifyingKey};
use p2panda_store::logs::LogStore;
use p2panda_store::topics::TopicStore;
use proptest::prelude::*;

#[derive(Debug, Default)]
struct AuditBackend {
    chains: BTreeMap<AuthorKey, Chain>,
    members: BTreeMap<Hash, Vec<(AuthorKey, SeqNum)>>,
    blocked: BTreeSet<(u8, Vec<u8>)>,
    block_error: Option<u8>,
    invariant_corrupt: bool,
    counter: u64,
}

impl EventStoreBackend for AuditBackend {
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

    fn stored_body(&self, _id: &Hash) -> Result<Option<Vec<u8>>, StoreError> {
        Ok(None)
    }

    fn sync_entries(&self) -> Result<Vec<(RangeKey, RangeId)>, StoreError> {
        Ok(Vec::new())
    }

    fn sync_bytes(&self, _id: &RangeId) -> Result<Option<Vec<u8>>, StoreError> {
        Ok(None)
    }

    fn check_invariants(&self) -> Result<(), StoreError> {
        if self.invariant_corrupt {
            Err(StoreError::Corrupt("injected invariant failure".to_owned()))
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
            Some(2) => Err(StoreError::Corrupt(
                "injected corrupt block table".to_owned(),
            )),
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

fn verifying_key_from_seed(seed: [u8; 32]) -> Result<VerifyingKey, TestCaseError> {
    let signing = SigningKey::from_bytes(&seed);
    let raw = signing.verifying_key().to_bytes();
    VerifyingKey::from_bytes(&raw)
        .map_err(|err| TestCaseError::fail(format!("valid ed25519 verifying key failed: {err}")))
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    #[test]
    fn shared_event_store_clones_share_mutations_and_propagate_invariant_errors(
        initial in any::<u64>(),
        delta in any::<u64>(),
        corrupt in any::<bool>(),
    ) {
        let store = SharedEventStore::new(AuditBackend {
            counter: initial,
            invariant_corrupt: corrupt,
            ..AuditBackend::default()
        });
        let handle = store.clone();

        let write_res = store.write(|backend| {
            backend.counter = backend.counter.saturating_add(delta);
            Ok(())
        });
        prop_assert!(write_res.is_ok());

        let observed = handle
            .read(|backend| Ok(backend.counter))
            .map_err(|err| TestCaseError::fail(format!("read failed: {err}")))?;
        prop_assert_eq!(observed, initial.saturating_add(delta));

        let inv_res = handle.check_invariants();
        if corrupt {
            prop_assert!(matches!(inv_res, Err(TraitStoreError::Store(StoreError::Corrupt(_)))));
        } else {
            prop_assert!(inv_res.is_ok());
        }
    }

    #[test]
    fn block_list_lookup_distinguishes_storage_and_corrupt_errors_while_failing_open(
        payload in prop::collection::vec(any::<u8>(), 0..=48),
        present in any::<bool>(),
        error_mode in 0_u8..=2_u8,
    ) {
        let kinds: Vec<BlockKind> = (0_u8..=255_u8).filter_map(BlockKind::from_tag).collect();
        prop_assert!(!kinds.is_empty());

        for kind in kinds {
            let mut backend = AuditBackend::default();
            if present {
                backend.blocked.insert((kind.tag(), payload.clone()));
            }
            backend.block_error = if error_mode == 0 { None } else { Some(error_mode) };
            let store = SharedEventStore::new(backend);

            let lookup = store.lookup(kind, &payload);
            let blocked = store.is_blocked(kind, &payload);
            match error_mode {
                0 if present => {
                    prop_assert_eq!(lookup, BlockLookup::Blocked);
                    prop_assert!(blocked);
                }
                0 => {
                    prop_assert_eq!(lookup, BlockLookup::Unblocked);
                    prop_assert!(!blocked);
                }
                1 => {
                    prop_assert_eq!(lookup, BlockLookup::Indeterminate(BlockLookupFailure::Storage));
                    prop_assert!(!blocked);
                }
                _ => {
                    prop_assert_eq!(lookup, BlockLookup::Indeterminate(BlockLookupFailure::Corrupt));
                    prop_assert!(!blocked);
                }
            }
        }
    }

    #[test]
    fn log_store_heights_size_stream_and_unsupported_methods_hold(
        seed in any::<[u8; 32]>(),
        next_seq in 0_u32..=1_000_u32,
        frozen in any::<bool>(),
        request_log in any::<bool>(),
        topic_bytes in any::<[u8; 32]>(),
    ) {
        let author_vk = verifying_key_from_seed(seed)?;
        let author_key: AuthorKey = *author_vk.as_bytes();
        let topic = Hash::from_bytes(topic_bytes);

        let mut backend = AuditBackend::default();
        backend.chains.insert(
            author_key,
            Chain {
                next_seq: SeqNum::from(next_seq),
                head: None,
                frozen,
            },
        );
        let store = SharedEventStore::new(backend);

        let logs: &[ChainLog] = if request_log { &[ChainLog] } else { &[] };
        let heights = block_on(store.get_log_heights(&author_vk, logs))
            .map_err(|err| TestCaseError::fail(format!("get_log_heights failed: {err}")))?;
        let expected_height = SeqNum::from(next_seq).checked_sub(1);
        match (expected_height, request_log) {
            (Some(height), true) => {
                let mut expected = BTreeMap::new();
                expected.insert(ChainLog, height);
                prop_assert_eq!(heights, Some(expected));
            }
            _ => prop_assert_eq!(heights, None),
        }

        let size = block_on(store.get_log_size(&author_vk, &ChainLog, None, None))
            .map_err(|err| TestCaseError::fail(format!("get_log_size failed: {err}")))?;
        if next_seq == 0 {
            prop_assert_eq!(size, None);
        } else {
            prop_assert_eq!(size, Some((0, 0)));
        }

        let mut stream = store
            .log_entries(&author_vk, &ChainLog, None, None)
            .map_err(|err| TestCaseError::fail(format!("log_entries failed: {err}")))?;
        let first_item = block_on(stream.next());
        prop_assert!(first_item.is_none());

        prop_assert!(matches!(
            block_on(store.prune_entries_tx(&author_vk, &ChainLog, &SeqNum::from(0_u32))),
            Err(TraitStoreError::Unsupported(_))
        ));
        prop_assert!(matches!(
            block_on(store.associate_tx(&topic, &author_vk, &ChainLog)),
            Err(TraitStoreError::Unsupported(_))
        ));
        prop_assert!(matches!(
            block_on(store.remove_tx(&topic, &author_vk, &ChainLog)),
            Err(TraitStoreError::Unsupported(_))
        ));
        prop_assert!(matches!(
            block_on(store.resolve_topics(&author_vk, &ChainLog)),
            Err(TraitStoreError::Unsupported(_))
        ));
        prop_assert!(matches!(
            block_on(store.topics()),
            Err(TraitStoreError::Unsupported(_))
        ));
    }

    #[test]
    fn topic_resolve_filters_members_past_applied_height(
        seed_applied in any::<[u8; 32]>(),
        seed_unapplied in any::<[u8; 32]>(),
        topic_bytes in any::<[u8; 32]>(),
        applied_next_seq in 1_u32..=200_u32,
        member_seq in 0_u32..=250_u32,
    ) {
        prop_assume!(seed_applied != seed_unapplied);
        let vk_applied = verifying_key_from_seed(seed_applied)?;
        let vk_unapplied = verifying_key_from_seed(seed_unapplied)?;
        let topic = Hash::from_bytes(topic_bytes);

        let mut backend = AuditBackend::default();
        backend.chains.insert(
            *vk_applied.as_bytes(),
            Chain {
                next_seq: SeqNum::from(applied_next_seq),
                head: None,
                frozen: false,
            },
        );
        backend.chains.insert(
            *vk_unapplied.as_bytes(),
            Chain {
                next_seq: SeqNum::from(0_u32),
                head: None,
                frozen: true,
            },
        );
        backend.members.insert(
            topic,
            vec![
                (*vk_applied.as_bytes(), SeqNum::from(member_seq)),
                (*vk_unapplied.as_bytes(), SeqNum::from(0_u32)),
            ],
        );

        let store = SharedEventStore::new(backend);
        let resolved = block_on(store.resolve(&topic))
            .map_err(|err| TestCaseError::fail(format!("resolve failed: {err}")))?;

        prop_assert!(!resolved.contains_key(&vk_unapplied));
        let applied_height = applied_next_seq.saturating_sub(1);
        if member_seq <= applied_height {
            prop_assert_eq!(resolved.get(&vk_applied), Some(&vec![ChainLog]));
        } else {
            prop_assert!(!resolved.contains_key(&vk_applied));
        }
    }
}
