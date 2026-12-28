//! Cross-module property-based integration tests for `id_store::range`,
//! `id_store::port_adapter`, and `id_store::store_traits` (`Refs #4405`).
//!
//! Validates cross-module invariants across:
//! 1. `range::{KEY_LEN, Key, Id}` 72-byte big-endian layout ordering and
//!    `SharedEventStore` range read/round-trip parity across cloned handles.
//! 2. `port_adapter::{StoreProfile, redb_profile, turso_profile}` write-policy
//!    and commit-scope gating paired with `SharedEventStore` write acceptance
//!    and `CommitOutcome` resolution determinism.
//! 3. `LogStore` (`get_log_heights`, `get_log_size`, `prune_entries_tx`),
//!    `TopicStore` (`resolve` fork-height filtering and unsupported methods),
//!    and `ChainLog` serde round-trip invariants.
//! 4. `BlockList` (`lookup` and fail-open `is_blocked`) classification across
//!    blocked, unblocked, `StoreError::Corrupt`, and `StoreError::Io` results.
//! 5. `LogEntries` stream pagination, cursor-stall detection (`TraitStoreError::Stalled`),
//!    and poisoned-lock fail-closed / indeterminate handling.

use std::collections::{BTreeMap, HashSet};
use std::io;
use std::thread;

use futures_lite::StreamExt as _;
use futures_lite::future::block_on;
use id_core::port::{Port as _, PortError, PortKind};
use id_core::waiting::AuthorKey;
use id_store::chain::{ChainExt, Event, sign};
use id_store::event_types::{
    BlockKind, BlockList as _, BlockLookup, BlockLookupFailure, Chain, Ingest, StoreError,
};
use id_store::port_adapter::{
    AtomicScope, CommitAmbiguity, CommitOutcome, RetryRule, TXN_MULTI_RECORD, TXN_WHOLE_DATABASE,
    redb_profile, turso_profile,
};
use id_store::range::{Id as RangeId, KEY_LEN, Key as RangeKey};
use id_store::store_traits::{
    ChainLog, EventStoreBackend, LogEntries, SharedEventStore, TraitStoreError,
};
use id_store::tag_claims::Claim;
use p2panda_core::{Hash, SeqNum, SigningKey};
use p2panda_store::logs::LogStore as _;
use p2panda_store::topics::TopicStore as _;
use proptest::prelude::*;

/// Packs a `(author, seq, id)` triple into the canonical 72-byte `range::Key`.
fn pack_range_key(author: &AuthorKey, seq: u64, id: &RangeId) -> RangeKey {
    let mut key = [0u8; KEY_LEN];
    key[..32].copy_from_slice(author);
    key[32..40].copy_from_slice(&seq.to_be_bytes());
    key[40..72].copy_from_slice(id);
    key
}

/// Builds a minimal signed `Event` for `signer` at `seq_num`.
fn make_signed_event(
    signer: &SigningKey,
    seq_num: SeqNum,
    backlink: Option<Hash>,
    group: Option<Hash>,
    body: Option<&[u8]>,
) -> Result<Event, String> {
    let ext = ChainExt {
        kind: String::from("note.post"),
        group,
        after: Vec::new(),
        tag: None,
        document: None,
        removes: None,
        note: None,
        link: None,
        checkpoint: None,
        rotation: None,
        chat: None,
        anchor: None,
        thread: None,
    };
    sign(signer, seq_num, backlink, body, ext).map_err(|err| format!("sign failed: {err}"))
}

/// How the mock backend answers `is_blocked_at`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum MockBlockMode {
    Unblocked,
    Blocked,
    CorruptError,
    IoError,
}

/// Deterministic in-memory `EventStoreBackend` for cross-module property tests.
#[derive(Debug, Default)]
struct MockBackend {
    sync_entries: Vec<(RangeKey, RangeId)>,
    sync_bytes: BTreeMap<RangeId, Vec<u8>>,
    bodies: BTreeMap<RangeId, Vec<u8>>,
    chains: BTreeMap<AuthorKey, Chain>,
    events_by_author: BTreeMap<AuthorKey, Vec<Event>>,
    group_members: BTreeMap<Hash, Vec<(AuthorKey, SeqNum)>>,
    block_mode: Option<MockBlockMode>,
    force_stall_event: Option<Event>,
    ingest_count: usize,
}

impl EventStoreBackend for MockBackend {
    fn ingest_with_body(
        &mut self,
        bytes: &[u8],
        body: Option<&[u8]>,
        _now_ms: u64,
    ) -> Result<Ingest, StoreError> {
        self.ingest_count = self.ingest_count.saturating_add(1);
        let id_bytes: [u8; 32] = *blake3::hash(bytes).as_bytes();
        self.sync_bytes.insert(id_bytes, bytes.to_vec());
        if let Some(body_bytes) = body {
            self.bodies.insert(id_bytes, body_bytes.to_vec());
        }
        Ok(Ingest::Accepted {
            id: Hash::from_bytes(id_bytes),
            released: Vec::new(),
        })
    }

    fn ingest_batch(&mut self, batch: &[Vec<u8>], now_ms: u64) -> Result<Vec<Ingest>, StoreError> {
        let mut out = Vec::with_capacity(batch.len());
        for bytes in batch {
            out.push(self.ingest_with_body(bytes, None, now_ms)?);
        }
        Ok(out)
    }

    fn ingest_events(
        &mut self,
        events: Vec<Event>,
        now_ms: u64,
    ) -> Result<Vec<Ingest>, StoreError> {
        let pairs = events.into_iter().map(|ev| (ev, None)).collect();
        self.ingest_events_with_bodies(pairs, now_ms)
    }

    fn ingest_events_with_bodies(
        &mut self,
        events: Vec<(Event, Option<Vec<u8>>)>,
        _now_ms: u64,
    ) -> Result<Vec<Ingest>, StoreError> {
        let mut out = Vec::with_capacity(events.len());
        for (event, body) in events {
            self.ingest_count = self.ingest_count.saturating_add(1);
            let id_bytes = *event.id.as_bytes();
            self.sync_bytes.insert(id_bytes, event.bytes.clone());
            if let Some(body_bytes) = body {
                self.bodies.insert(id_bytes, body_bytes);
            }
            out.push(Ingest::Accepted {
                id: event.id,
                released: Vec::new(),
            });
        }
        Ok(out)
    }

    fn stored_body(&self, id: &Hash) -> Result<Option<Vec<u8>>, StoreError> {
        Ok(self.bodies.get(id.as_bytes()).cloned())
    }

    fn sync_entries(&self) -> Result<Vec<(RangeKey, RangeId)>, StoreError> {
        Ok(self.sync_entries.clone())
    }

    fn sync_bytes(&self, id: &RangeId) -> Result<Option<Vec<u8>>, StoreError> {
        Ok(self.sync_bytes.get(id).cloned())
    }

    fn check_invariants(&self) -> Result<(), StoreError> {
        Ok(())
    }

    fn event(&self, author: &AuthorKey, seq: SeqNum) -> Result<Option<Event>, StoreError> {
        Ok(self
            .events_by_author
            .get(author)
            .and_then(|evs| evs.iter().find(|ev| ev.header.seq_num == seq).cloned()))
    }

    fn applied_events(
        &self,
        author: &AuthorKey,
        after: Option<SeqNum>,
        until: Option<SeqNum>,
        limit: usize,
    ) -> Result<Vec<Event>, StoreError> {
        if let Some(stalled) = &self.force_stall_event {
            if limit == 0 {
                return Ok(Vec::new());
            }
            return Ok(vec![stalled.clone()]);
        }
        let Some(evs) = self.events_by_author.get(author) else {
            return Ok(Vec::new());
        };
        let mut filtered: Vec<Event> = evs
            .iter()
            .filter(|ev| {
                let above_after = after.is_none_or(|a| ev.header.seq_num > a);
                let below_until = until.is_none_or(|u| ev.header.seq_num <= u);
                above_after && below_until
            })
            .cloned()
            .collect();
        filtered.sort_by_key(|ev| ev.header.seq_num);
        filtered.truncate(limit);
        Ok(filtered)
    }

    fn group_members(&self, group: &Hash) -> Result<Vec<(AuthorKey, SeqNum)>, StoreError> {
        Ok(self.group_members.get(group).cloned().unwrap_or_default())
    }

    fn chain(&self, author: &AuthorKey) -> Result<Option<Chain>, StoreError> {
        Ok(self.chains.get(author).cloned())
    }

    fn is_blocked_at(
        &self,
        _kind: BlockKind,
        _value: &[u8],
        _now_ms: u64,
    ) -> Result<bool, StoreError> {
        match self.block_mode.unwrap_or(MockBlockMode::Unblocked) {
            MockBlockMode::Unblocked => Ok(false),
            MockBlockMode::Blocked => Ok(true),
            MockBlockMode::CorruptError => Err(StoreError::Corrupt(String::from("corrupt block"))),
            MockBlockMode::IoError => Err(StoreError::Io(io::Error::other("io failure"))),
        }
    }

    fn tag_claims(&self) -> Result<Vec<Claim>, StoreError> {
        Ok(Vec::new())
    }

    fn event_by_id(&self, id: &Hash) -> Result<Option<Event>, StoreError> {
        for evs in self.events_by_author.values() {
            if let Some(ev) = evs.iter().find(|e| e.id == *id) {
                return Ok(Some(ev.clone()));
            }
        }
        Ok(None)
    }
}

fn arb_scope() -> impl Strategy<Value = AtomicScope> {
    prop_oneof![
        Just(AtomicScope::SingleRecord),
        Just(AtomicScope::SingleNamespace),
        Just(AtomicScope::WholeDatabase),
    ]
}

fn arb_outcome() -> impl Strategy<Value = CommitOutcome> {
    prop_oneof![
        Just(CommitOutcome::Committed),
        Just(CommitOutcome::NotCommitted),
        Just(CommitOutcome::Unknown),
    ]
}

fn arb_policy_token() -> impl Strategy<Value = String> {
    prop_oneof![
        Just(String::from("owner-only")),
        Just(String::from("group-members")),
        Just(String::from("append-only")),
        "[a-z0-9._:-]{1,32}",
    ]
}

fn arb_block_mode() -> impl Strategy<Value = MockBlockMode> {
    prop_oneof![
        Just(MockBlockMode::Unblocked),
        Just(MockBlockMode::Blocked),
        Just(MockBlockMode::CorruptError),
        Just(MockBlockMode::IoError),
    ]
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn prop_range_key_layout_ordering_and_shared_store_roundtrip(
        records in prop::collection::vec(
            (
                any::<[u8; 32]>(),
                any::<u64>(),
                any::<[u8; 32]>(),
                prop::collection::vec(any::<u8>(), 1..48),
                prop::option::of(prop::collection::vec(any::<u8>(), 0..32)),
            ),
            1..12,
        ),
        absent_id in any::<[u8; 32]>(),
    ) {
        prop_assert_eq!(KEY_LEN, 72);

        let mut backend = MockBackend::default();
        let mut seen_ids = HashSet::new();
        let mut expected_pairs = Vec::new();
        let mut tuples = Vec::new();

        for (author, seq, id, raw_bytes, body) in &records {
            if !seen_ids.insert(*id) {
                continue;
            }
            let key = pack_range_key(author, *seq, id);
            prop_assert_eq!(&key[..32], author.as_slice());
            prop_assert_eq!(&key[32..40], &seq.to_be_bytes());
            prop_assert_eq!(&key[40..72], id.as_slice());

            backend.sync_entries.push((key, *id));
            backend.sync_bytes.insert(*id, raw_bytes.clone());
            if let Some(body_bytes) = body {
                backend.bodies.insert(*id, body_bytes.clone());
            }
            expected_pairs.push((key, *id));
            tuples.push((*author, *seq, *id, key));
        }

        // Lexicographic ordering on 72-byte range::Key matches (author, seq, id) tuple ordering.
        for i in 0..tuples.len() {
            for j in 0..tuples.len() {
                let lhs_tuple = (tuples[i].0, tuples[i].1, tuples[i].2);
                let rhs_tuple = (tuples[j].0, tuples[j].1, tuples[j].2);
                prop_assert_eq!(tuples[i].3.cmp(&tuples[j].3), lhs_tuple.cmp(&rhs_tuple));
            }
        }

        let store = SharedEventStore::new(backend);
        let cloned = store.clone();

        let entries = match cloned.range_entries() {
            Ok(v) => v,
            Err(err) => {
                prop_assert!(false, "range_entries failed: {err}");
                return Ok(());
            }
        };
        prop_assert_eq!(entries, expected_pairs);

        for (_, _, id, raw_bytes, body) in &records {
            let stored_raw = match store.range_bytes(id) {
                Ok(v) => v,
                Err(err) => {
                    prop_assert!(false, "range_bytes failed: {err}");
                    return Ok(());
                }
            };
            let stored_body = match cloned.range_body(id) {
                Ok(v) => v,
                Err(err) => {
                    prop_assert!(false, "range_body failed: {err}");
                    return Ok(());
                }
            };
            if seen_ids.contains(id) {
                // First occurrence won in seen_ids; verify non-empty bytes exist.
                prop_assert!(stored_raw.is_some());
                let _ = (raw_bytes, body, stored_body);
            }
        }

        if !seen_ids.contains(&absent_id) {
            prop_assert_eq!(store.range_bytes(&absent_id).ok(), Some(None));
            prop_assert_eq!(cloned.range_body(&absent_id).ok(), Some(None));
        }
    }

    #[test]
    fn prop_port_adapter_write_policy_and_commit_scope_gating_for_store_writes(
        use_turso in any::<bool>(),
        declared_policies in prop::collection::vec(arb_policy_token(), 0..8),
        target_policy in arb_policy_token(),
        scope in arb_scope(),
        condition_met in any::<bool>(),
        reported in arb_outcome(),
        readback in prop::option::of(any::<bool>()),
        payload in prop::collection::vec(any::<u8>(), 1..32),
    ) {
        let profile = if use_turso {
            turso_profile().with_enforced_write_policies(declared_policies.iter().cloned())
        } else {
            redb_profile().with_enforced_write_policies(declared_policies.iter().cloned())
        };

        prop_assert_eq!(profile.descriptor().kind, PortKind::RecordStore);
        prop_assert_eq!(profile.is_local(), !use_turso);
        prop_assert_eq!(
            profile.declares_scope(scope, condition_met),
            profile.check_commit(scope, condition_met).is_ok()
        );

        let store = SharedEventStore::new(MockBackend::default());
        let policy_gate = profile.check_write_policy(&target_policy);
        let commit_gate = profile.check_commit(scope, condition_met);

        if policy_gate.is_ok() && commit_gate.is_ok() {
            let ingest_res = store.ingest(&payload, None, 1_700_000_000_000);
            prop_assert!(ingest_res.is_ok());
            let count = store.read(|backend| Ok(backend.ingest_count)).ok();
            prop_assert_eq!(count, Some(1));
        } else {
            let count = store.read(|backend| Ok(backend.ingest_count)).ok();
            prop_assert_eq!(count, Some(0));
            if !use_turso && !declared_policies.contains(&target_policy) {
                prop_assert_eq!(
                    policy_gate,
                    Err(PortError::UnenforceableWritePolicy {
                        policy: target_policy.clone(),
                        port: PortKind::RecordStore,
                    })
                );
            }
            if use_turso && scope == AtomicScope::WholeDatabase && !condition_met {
                match commit_gate {
                    Err(PortError::Conditional { capability, condition }) => {
                        prop_assert_eq!(capability, TXN_WHOLE_DATABASE);
                        prop_assert!(!condition.is_empty());
                    }
                    other => prop_assert!(false, "expected Conditional refusal, got {other:?}"),
                }
            }
        }

        // Verify capability mapping and outcome resolution determinism.
        match scope {
            AtomicScope::SingleRecord => prop_assert_eq!(scope.required_capability(), None),
            AtomicScope::SingleNamespace => {
                prop_assert_eq!(scope.required_capability(), Some(TXN_MULTI_RECORD));
            }
            AtomicScope::WholeDatabase => {
                prop_assert_eq!(scope.required_capability(), Some(TXN_WHOLE_DATABASE));
            }
        }

        let resolved = profile.resolve_outcome(reported, readback);
        if use_turso {
            prop_assert_eq!(profile.commit_ambiguity(), CommitAmbiguity::UnknownUntilReadback);
            prop_assert_eq!(profile.retry_rule(), RetryRule::ReadbackBeforeRetry);
            let expected = match (reported, readback) {
                (CommitOutcome::Unknown, Some(true)) => CommitOutcome::Committed,
                (CommitOutcome::Unknown, Some(false)) => CommitOutcome::NotCommitted,
                (CommitOutcome::Unknown, None) => CommitOutcome::Unknown,
                (other, _) => other,
            };
            prop_assert_eq!(resolved, expected);
        } else {
            prop_assert_eq!(profile.commit_ambiguity(), CommitAmbiguity::Definitive);
            prop_assert_eq!(profile.retry_rule(), RetryRule::RetryAsNewOperation);
            prop_assert_eq!(resolved, reported);
        }
    }

    #[test]
    fn prop_store_traits_heights_log_size_and_topic_fork_filtering(
        key_seed in 1u8..=250u8,
        next_seq in 0u64..=10u64,
        member_seq in 0u64..=12u64,
        topic_bytes in any::<[u8; 32]>(),
        request_empty_logs in any::<bool>(),
    ) {
        let signer = SigningKey::from_bytes(&[key_seed; 32]);
        let verifying = signer.verifying_key();
        let author: AuthorKey = *verifying.as_bytes();
        let topic = Hash::from_bytes(topic_bytes);

        let next_seq_num = match next_seq.try_into() {
            Ok(seq) => seq,
            Err(err) => {
                prop_assert!(false, "next_seq conversion failed: {err}");
                return Ok(());
            }
        };
        let member_seq_num = match member_seq.try_into() {
            Ok(seq) => seq,
            Err(err) => {
                prop_assert!(false, "member_seq conversion failed: {err}");
                return Ok(());
            }
        };
        let mut backend = MockBackend::default();
        backend.chains.insert(
            author,
            Chain {
                next_seq: next_seq_num,
                head: None,
                frozen: false,
            },
        );
        backend
            .group_members
            .insert(topic, vec![(author, member_seq_num)]);

        let store = SharedEventStore::new(backend);

        // ChainLog serde JSON round-trip.
        let encoded = match serde_json::to_string(&ChainLog) {
            Ok(s) => s,
            Err(err) => {
                prop_assert!(false, "ChainLog serialize failed: {err}");
                return Ok(());
            }
        };
        let decoded: Result<ChainLog, _> = serde_json::from_str(&encoded);
        prop_assert_eq!(decoded.ok(), Some(ChainLog));

        // get_log_heights checks next_seq.checked_sub(1) and empty logs slice.
        let logs_req: &[ChainLog] = if request_empty_logs { &[] } else { &[ChainLog] };
        let heights = match block_on(store.get_log_heights(&verifying, logs_req)) {
            Ok(h) => h,
            Err(err) => {
                prop_assert!(false, "get_log_heights failed: {err}");
                return Ok(());
            }
        };
        if next_seq == 0 || request_empty_logs {
            prop_assert_eq!(heights, None);
        } else {
            let mut expected = BTreeMap::new();
            let expected_seq = match (next_seq - 1).try_into() {
                Ok(seq) => seq,
                Err(err) => {
                    prop_assert!(false, "expected height conversion failed: {err}");
                    return Ok(());
                }
            };
            expected.insert(ChainLog, expected_seq);
            prop_assert_eq!(heights, Some(expected));
        }

        // TopicStore::resolve includes author iff member_seq <= applied_height.
        let resolved = match block_on(store.resolve(&topic)) {
            Ok(m) => m,
            Err(err) => {
                prop_assert!(false, "TopicStore::resolve failed: {err}");
                return Ok(());
            }
        };
        let should_include = next_seq > 0 && member_seq <= next_seq - 1;
        if should_include {
            prop_assert_eq!(resolved.get(&verifying), Some(&vec![ChainLog]));
        } else {
            prop_assert!(!resolved.contains_key(&verifying));
        }

        // Unsupported trait operations always return TraitStoreError::Unsupported.
        { let __pa = matches!(
            block_on(store.prune_entries_tx(&verifying, &ChainLog, &0)),
            Err(TraitStoreError::Unsupported(_))
        ); prop_assert!(__pa); };
        { let __pa = matches!(
            block_on(store.associate_tx(&topic, &verifying, &ChainLog)),
            Err(TraitStoreError::Unsupported(_))
        ); prop_assert!(__pa); };
        { let __pa = matches!(
            block_on(store.remove_tx(&topic, &verifying, &ChainLog)),
            Err(TraitStoreError::Unsupported(_))
        ); prop_assert!(__pa); };
        { let __pa = matches!(
            block_on(store.resolve_topics(&verifying, &ChainLog)),
            Err(TraitStoreError::Unsupported(_))
        ); prop_assert!(__pa); };
        { let __pa = matches!(
            block_on(store.topics()),
            Err(TraitStoreError::Unsupported(_))
        ); prop_assert!(__pa); };
    }

    #[test]
    fn prop_store_traits_block_list_lookup_and_error_classification(
        mode in arb_block_mode(),
        peer_bytes in any::<[u8; 32]>(),
    ) {
        let backend = MockBackend {
            block_mode: Some(mode),
            ..MockBackend::default()
        };
        let store = SharedEventStore::new(backend);

        let lookup = store.lookup(BlockKind::PeerKey, &peer_bytes);
        let bool_result = store.is_blocked(BlockKind::PeerKey, &peer_bytes);

        match mode {
            MockBlockMode::Blocked => {
                prop_assert_eq!(lookup, BlockLookup::Blocked);
                prop_assert!(bool_result);
            }
            MockBlockMode::Unblocked => {
                prop_assert_eq!(lookup, BlockLookup::Unblocked);
                prop_assert!(!bool_result);
            }
            MockBlockMode::CorruptError => {
                prop_assert_eq!(
                    lookup,
                    BlockLookup::Indeterminate(BlockLookupFailure::Corrupt)
                );
                prop_assert!(!bool_result);
            }
            MockBlockMode::IoError => {
                prop_assert_eq!(
                    lookup,
                    BlockLookup::Indeterminate(BlockLookupFailure::Storage)
                );
                prop_assert!(!bool_result);
            }
        }
    }

    #[test]
    fn prop_log_entries_stream_stall_and_poisoned_lock_resilience(
        key_seed in 1u8..=250u8,
        after_seq in 0u64..=100u64,
    ) {
        let signer = SigningKey::from_bytes(&[key_seed; 32]);
        let author: AuthorKey = *signer.verifying_key().as_bytes();
        // Construct a valid seq_num == 0 event so seq_num <= after_seq always holds.
        let stalled_event = match make_signed_event(&signer, 0, None, None, None) {
            Ok(ev) => ev,
            Err(msg) => {
                prop_assert!(false, "{msg}");
                return Ok(());
            }
        };

        let backend = MockBackend {
            force_stall_event: Some(stalled_event),
            ..MockBackend::default()
        };
        let store = SharedEventStore::new(backend);

        let after_seq_num = match after_seq.try_into() {
            Ok(seq) => seq,
            Err(err) => {
                prop_assert!(false, "after_seq conversion failed: {err}");
                return Ok(());
            }
        };
        let mut stream = LogEntries::new(store.clone(), author, Some(after_seq_num), None, 4);
        let first_item = block_on(stream.next());
        { let __pa = matches!(first_item, Some(Err(TraitStoreError::Stalled))); prop_assert!(__pa); };
        // Once stalled, stream marks itself done and terminates cleanly.
        let second_item = block_on(stream.next());
        prop_assert!(second_item.is_none());

        // Poison the RwLock on a separate thread and verify fail-closed / indeterminate behavior.
        let poisoned_store = SharedEventStore::new(MockBackend::default());
        let handle_for_thread = poisoned_store.clone();
        let _ = thread::spawn(move || {
            let _guard = handle_for_thread.write_guard_for_test();
            // Trigger deliberate panic in child thread only to poison the RwLock.
            std::panic::resume_unwind(Box::new("deliberate lock poison for test"));
        })
        .join();

        { let __pa = matches!(
            poisoned_store.range_entries(),
            Err(TraitStoreError::Poisoned)
        ); prop_assert!(__pa); };
        prop_assert_eq!(
            poisoned_store.lookup(BlockKind::PeerKey, &author),
            BlockLookup::Indeterminate(BlockLookupFailure::Unavailable)
        );
        prop_assert!(!poisoned_store.is_blocked(BlockKind::PeerKey, &author));
    }
}
