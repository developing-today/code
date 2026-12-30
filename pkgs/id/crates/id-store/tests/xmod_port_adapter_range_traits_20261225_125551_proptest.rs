//! Cross-module property-based tests for `port_adapter`, `range`, and
//! `store_traits` (Refs #4405).
//!
//! Covers:
//! 1. `AtomicScope` total order, `required_capability`, and `redb_profile` vs
//!    `turso_profile` `declares_scope` / `check_commit` parity.
//! 2. `StoreProfile::with_enforced_write_policies` deduplication and local vs
//!    hosted `check_write_policy` gating.
//! 3. `StoreProfile::resolve_outcome` determinism across `Definitive` and
//!    `UnknownUntilReadback` profiles for all `(CommitOutcome, Option<bool>)`.
//! 4. `range::{KEY_LEN, Key, Id}` 72-byte big-endian layout round-trip and
//!    lexicographic ordering parity with `(author, seq, id)`.
//! 5. `SharedEventStore` clone coherence across `ingest`, `ingest_batch`,
//!    `range_entries`, `range_bytes`, `range_body`, `check_invariants`, and
//!    `ChainLog` JSON round-trip.
//! 6. Policy- and scope-gated ingest pairing `StoreProfile` checks with
//!    `SharedEventStore` so refused writes leave store state untouched.

#![allow(clippy::expect_used, clippy::panic, clippy::unwrap_used)]

use std::collections::BTreeMap;

use id_core::port::{Port as _, PortError, PortKind};
use id_core::waiting::AuthorKey;
use id_store::chain::Event;
use id_store::event_types::{BlockKind, Chain, Ingest, StoreError};
use id_store::port_adapter::{
    AtomicScope, CommitAmbiguity, CommitOutcome, RetryRule, TXN_MULTI_RECORD, TXN_WHOLE_DATABASE,
    redb_profile, turso_profile,
};
use id_store::range::{Id as RangeId, KEY_LEN, Key as RangeKey};
use id_store::store_traits::{ChainLog, EventStoreBackend, SharedEventStore};
use id_store::tag_claims::Claim;
use p2panda_core::{Hash, SeqNum};
use proptest::prelude::*;

fn pack_range_key(author: &AuthorKey, seq: u64, id: &RangeId) -> RangeKey {
    let mut key = [0u8; KEY_LEN];
    key[..32].copy_from_slice(author);
    key[32..40].copy_from_slice(&seq.to_be_bytes());
    key[40..72].copy_from_slice(id);
    key
}

fn unpack_range_key(key: &RangeKey) -> (AuthorKey, u64, RangeId) {
    let mut author = [0u8; 32];
    author.copy_from_slice(&key[..32]);
    let mut seq_bytes = [0u8; 8];
    seq_bytes.copy_from_slice(&key[32..40]);
    let mut id = [0u8; 32];
    id.copy_from_slice(&key[40..72]);
    (author, u64::from_be_bytes(seq_bytes), id)
}

#[derive(Debug, Default)]
struct MockBackend {
    entries: Vec<(RangeKey, RangeId)>,
    bytes_by_id: BTreeMap<RangeId, Vec<u8>>,
    bodies_by_id: BTreeMap<RangeId, Vec<u8>>,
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
        let id_bytes = *blake3::hash(bytes).as_bytes();
        let seq = u64::try_from(self.ingest_count).unwrap_or(u64::MAX);
        let key = pack_range_key(&[0u8; 32], seq, &id_bytes);
        self.entries.push((key, id_bytes));
        self.bytes_by_id.insert(id_bytes, bytes.to_vec());
        if let Some(body_bytes) = body {
            self.bodies_by_id.insert(id_bytes, body_bytes.to_vec());
        }
        Ok(Ingest::Accepted {
            id: Hash::from_bytes(id_bytes),
            released: Vec::new(),
        })
    }

    fn ingest_batch(&mut self, batch: &[Vec<u8>], now_ms: u64) -> Result<Vec<Ingest>, StoreError> {
        let mut out = Vec::with_capacity(batch.len());
        for item in batch {
            out.push(self.ingest_with_body(item, None, now_ms)?);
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
        for (ev, body) in events {
            self.ingest_count = self.ingest_count.saturating_add(1);
            let id_bytes = *ev.id.as_bytes();
            self.bytes_by_id.insert(id_bytes, ev.bytes);
            if let Some(body_bytes) = body {
                self.bodies_by_id.insert(id_bytes, body_bytes);
            }
            out.push(Ingest::Accepted {
                id: ev.id,
                released: Vec::new(),
            });
        }
        Ok(out)
    }

    fn stored_body(&self, id: &Hash) -> Result<Option<Vec<u8>>, StoreError> {
        Ok(self.bodies_by_id.get(id.as_bytes()).cloned())
    }

    fn sync_entries(&self) -> Result<Vec<(RangeKey, RangeId)>, StoreError> {
        Ok(self.entries.clone())
    }

    fn sync_bytes(&self, id: &RangeId) -> Result<Option<Vec<u8>>, StoreError> {
        Ok(self.bytes_by_id.get(id).cloned())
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

fn arb_atomic_scope() -> impl Strategy<Value = AtomicScope> {
    prop_oneof![
        Just(AtomicScope::SingleRecord),
        Just(AtomicScope::SingleNamespace),
        Just(AtomicScope::WholeDatabase),
    ]
}

fn arb_commit_outcome() -> impl Strategy<Value = CommitOutcome> {
    prop_oneof![
        Just(CommitOutcome::Committed),
        Just(CommitOutcome::NotCommitted),
        Just(CommitOutcome::Unknown),
    ]
}

proptest! {
    #[test]
    fn prop_port_adapter_atomic_scope_and_capability_monotonicity(
        scope in arb_atomic_scope(),
        condition_met in any::<bool>(),
    ) {
        // AtomicScope total order and capability mapping.
        prop_assert!(AtomicScope::SingleRecord < AtomicScope::SingleNamespace);
        prop_assert!(AtomicScope::SingleNamespace < AtomicScope::WholeDatabase);
        prop_assert_eq!(AtomicScope::SingleRecord.required_capability(), None);
        prop_assert_eq!(
            AtomicScope::SingleNamespace.required_capability(),
            Some(TXN_MULTI_RECORD)
        );
        prop_assert_eq!(
            AtomicScope::WholeDatabase.required_capability(),
            Some(TXN_WHOLE_DATABASE)
        );

        let redb = redb_profile();
        let turso = turso_profile();

        // Profile metadata invariants.
        prop_assert!(redb.is_local());
        prop_assert!(!turso.is_local());
        prop_assert_eq!(redb.descriptor().kind, PortKind::RecordStore);
        prop_assert_eq!(turso.descriptor().kind, PortKind::RecordStore);
        prop_assert_eq!(redb.atomic_scope(), AtomicScope::WholeDatabase);
        prop_assert_eq!(redb.conditional_atomic_scope(), None);
        prop_assert_eq!(redb.commit_ambiguity(), CommitAmbiguity::Definitive);
        prop_assert_eq!(redb.retry_rule(), RetryRule::RetryAsNewOperation);

        prop_assert_eq!(turso.atomic_scope(), AtomicScope::SingleNamespace);
        prop_assert!(turso.conditional_atomic_scope().is_some());
        prop_assert_eq!(turso.commit_ambiguity(), CommitAmbiguity::UnknownUntilReadback);
        prop_assert_eq!(turso.retry_rule(), RetryRule::ReadbackBeforeRetry);

        // redb declares and allows every scope unconditionally.
        prop_assert!(redb.declares_scope(scope, condition_met));
        prop_assert!(redb.check_commit(scope, condition_met).is_ok());

        // turso allows SingleRecord/SingleNamespace unconditionally and WholeDatabase
        // only when condition_met is true.
        let turso_ok = scope <= AtomicScope::SingleNamespace || condition_met;
        prop_assert_eq!(turso.declares_scope(scope, condition_met), turso_ok);
        match turso.check_commit(scope, condition_met) {
            Ok(()) => prop_assert!(turso_ok),
            Err(PortError::Conditional { capability, .. }) => {
                prop_assert_eq!(scope, AtomicScope::WholeDatabase);
                prop_assert!(!condition_met);
                prop_assert_eq!(capability, TXN_WHOLE_DATABASE);
            }
            Err(other) => prop_assert!(false, "unexpected error: {other:?}"),
        }
    }

    #[test]
    fn prop_port_adapter_write_policy_dedup_and_local_vs_hosted_gating(
        policies in proptest::collection::vec("[a-z0-9._-]{1,16}", 1..=6),
        probe in "[a-z0-9._-]{1,16}",
    ) {
        // Duplicate input policies must deduplicate while preserving first-seen order.
        let mut doubled = policies.clone();
        doubled.extend(policies.iter().cloned());

        let redb = redb_profile().with_enforced_write_policies(doubled.clone());
        let turso = turso_profile().with_enforced_write_policies(doubled);

        let mut expected_unique = Vec::new();
        for p in &policies {
            if !expected_unique.contains(p) {
                expected_unique.push(p.clone());
            }
        }
        prop_assert_eq!(redb.enforced_write_policies(), expected_unique.as_slice());
        prop_assert_eq!(turso.enforced_write_policies(), expected_unique.as_slice());

        let is_registered = expected_unique.contains(&probe);
        prop_assert_eq!(redb.enforces_write_policy(&probe), is_registered);
        prop_assert_eq!(turso.enforces_write_policy(&probe), is_registered);

        // Local redb enforces registered policies fail-closed.
        match redb.check_write_policy(&probe) {
            Ok(()) => prop_assert!(is_registered),
            Err(PortError::UnenforceableWritePolicy { policy, port }) => {
                prop_assert!(!is_registered);
                prop_assert_eq!(&policy, &probe);
                prop_assert_eq!(port, PortKind::RecordStore);
            }
            Err(other) => prop_assert!(false, "unexpected error: {other:?}"),
        }

        // Hosted turso always passes local write-policy gate.
        prop_assert!(turso.check_write_policy(&probe).is_ok());
    }

    #[test]
    fn prop_port_adapter_resolve_outcome_definitive_vs_readback(
        reported in arb_commit_outcome(),
        readback in any::<Option<bool>>(),
    ) {
        let redb = redb_profile();
        let turso = turso_profile();

        // Definitive profile always returns reported outcome as-is.
        prop_assert_eq!(redb.resolve_outcome(reported, readback), reported);

        // Ambiguous profile resolves Unknown via readback, leaves definitive outcomes intact.
        let expected_turso = match (reported, readback) {
            (CommitOutcome::Unknown, Some(true)) => CommitOutcome::Committed,
            (CommitOutcome::Unknown, Some(false)) => CommitOutcome::NotCommitted,
            (CommitOutcome::Unknown, None) => CommitOutcome::Unknown,
            (other, _) => other,
        };
        prop_assert_eq!(turso.resolve_outcome(reported, readback), expected_turso);
    }

    #[test]
    fn prop_range_key_big_endian_lexicographic_order_invariants(
        a1 in any::<[u8; 32]>(),
        a2 in any::<[u8; 32]>(),
        s1 in any::<u64>(),
        s2 in any::<u64>(),
        id1 in any::<[u8; 32]>(),
        id2 in any::<[u8; 32]>(),
    ) {
        prop_assert_eq!(KEY_LEN, 72);
        let k1 = pack_range_key(&a1, s1, &id1);
        let k2 = pack_range_key(&a2, s2, &id2);

        prop_assert_eq!(unpack_range_key(&k1), (a1, s1, id1));
        prop_assert_eq!(unpack_range_key(&k2), (a2, s2, id2));

        // Bytewise order of 72-byte RangeKey must match tuple order (author, seq, id).
        prop_assert_eq!(k1.cmp(&k2), (a1, s1, id1).cmp(&(a2, s2, id2)));

        // Same author: boundary u64::MIN < u64::MAX under bytewise order.
        let k_min = pack_range_key(&a1, 0, &id1);
        let k_max = pack_range_key(&a1, u64::MAX, &id1);
        prop_assert!(k_min < k_max);
    }

    #[test]
    fn prop_shared_event_store_ingest_range_roundtrip_and_clone_coherence(
        payloads in proptest::collection::vec(proptest::collection::vec(any::<u8>(), 1..=48), 1..=5),
        now_ms in any::<u64>(),
    ) {
        let store_a = SharedEventStore::new(MockBackend::default());
        let store_b = store_a.clone();

        // Ingest first item individually, rest via ingest_batch.
        let first_res = store_a.ingest(&payloads[0], None, now_ms).expect("ingest first");
        let first_id = match first_res {
            Ingest::Accepted { id, .. } => *id.as_bytes(),
            other => {
                prop_assert!(false, "expected Accepted, got {other:?}");
                return Ok(());
            }
        };

        if payloads.len() > 1 {
            let batch_res = store_a
                .ingest_batch(&payloads[1..], now_ms)
                .expect("ingest batch");
            prop_assert_eq!(batch_res.len(), payloads.len() - 1);
        }

        // Cloned handle sees identical entries, bytes, and clean invariants.
        prop_assert!(store_b.check_invariants().is_ok());
        let entries = store_b.range_entries().expect("range_entries");
        prop_assert_eq!(entries.len(), payloads.len());
        prop_assert_eq!(
            store_b.range_bytes(&first_id).expect("range_bytes"),
            Some(payloads[0].clone())
        );
        prop_assert_eq!(store_b.range_body(&first_id).expect("range_body"), None);

        let count_via_read = store_b.read(|s| Ok(s.ingest_count)).expect("read count");
        prop_assert_eq!(count_via_read, payloads.len());

        // ChainLog serde round-trip.
        let encoded = serde_json::to_string(&ChainLog).expect("encode ChainLog");
        let decoded: ChainLog = serde_json::from_str(&encoded).expect("decode ChainLog");
        prop_assert_eq!(decoded, ChainLog);
    }

    #[test]
    fn prop_shared_event_store_policy_gated_ingest_and_commit_outcome(
        payload in proptest::collection::vec(any::<u8>(), 1..=64),
        policy in "[a-z]{3,12}",
        allow_policy in any::<bool>(),
        condition_met in any::<bool>(),
    ) {
        let store = SharedEventStore::new(MockBackend::default());
        let redb = if allow_policy {
            redb_profile().with_enforced_write_policies([policy.clone()])
        } else {
            redb_profile()
        };
        let turso = turso_profile();

        // Gate local write on policy + hosted whole-db write on condition_met.
        let gate_ok = redb.check_write_policy(&policy).is_ok()
            && turso
                .check_commit(AtomicScope::WholeDatabase, condition_met)
                .is_ok();

        if gate_ok {
            let ingested = store.ingest(&payload, None, 42).expect("gated ingest ok");
            let id = match ingested {
                Ingest::Accepted { id, .. } => *id.as_bytes(),
                other => {
                    prop_assert!(false, "expected Accepted, got {other:?}");
                    return Ok(());
                }
            };
            let observed = store.range_bytes(&id).expect("readback").is_some();
            prop_assert!(observed);
            prop_assert_eq!(
                turso.resolve_outcome(CommitOutcome::Unknown, Some(observed)),
                CommitOutcome::Committed
            );
        } else {
            // Refused before side effect: store stays empty and readback proves NotCommitted.
            let id = *blake3::hash(&payload).as_bytes();
            let observed = store.range_bytes(&id).expect("readback").is_some();
            prop_assert!(!observed);
            prop_assert_eq!(
                turso.resolve_outcome(CommitOutcome::Unknown, Some(observed)),
                CommitOutcome::NotCommitted
            );
            prop_assert_eq!(store.read(|s| Ok(s.ingest_count)).expect("read"), 0);
        }
    }
}
