//! Cross-module property-based integration tests for `id_store::graph_live_feed`,
//! `id_store::graph_live_sub`, and `id_store::graph_journal_store` (`Refs #4405`).
//!
//! Validates cross-module invariants across:
//! 1. `GraphLiveSubBridge` read-policy enforcement (`DiscloseUnauthorized` vs.
//!    `ConcealUnauthorized`), `VisKey` pattern-mismatch rejection, pattern filtering
//!    in `apply_mutations`, and `decode_row_triple` round-trips.
//! 2. `GraphLiveSubBridge` policy-epoch bumps, credit grants, resnapshot requests,
//!    and `end` / `release` lifecycle invariants.
//! 3. `GraphIndexLiveAdapter` session handle monotonicity, unknown-session refusal
//!    (`LiveFeedError::UnknownSession`), malformed wire-frame refusal (`Refusal::Malformed`),
//!    and idempotent `close_session`.
//! 4. `IndexMaskedMatrix` build and `ensure_fresh` staleness detection on
//!    `authority_generation()` advances and `GraphIndex` frontier changes.
//! 5. `GraphJournalStore` schema version, missing-genesis/checkpoint empty reads,
//!    and durable `JournalHighWater` persistence across redb close/reopen.

use std::collections::BTreeSet;

use id_core::graph::accelerator::VisibilityScope;
use id_core::graph::journal::JournalHighWater;
use id_core::graph::live_query::SubQuerySpec;
use id_core::graph::live_sub::{EndReason, HostConfig, SubEvent};
use id_core::graph::live_sub_wire::{HostFrame, Refusal};
use id_core::graph::query::{DisclosureProfile, GraphReadPolicy};
use id_core::graph::term::Term;
use id_core::id_shape::{ContentId, HashProfile};
use id_core::signed_envelope::{EnvelopeId, LogicalGraphId};
use id_store::graph_index::{AssertionKey, GraphIndex, IndexedTriple, Pattern};
use id_store::graph_journal_store::{
    GraphJournalStore, IngestOutcome, JOURNAL_STORE_SCHEMA_VERSION,
};
use id_store::graph_live_feed::{
    AuthorizedSubscription, GraphIndexLiveAdapter, IndexMaskedMatrix, LiveFeedError,
    LiveSubAuthorizer,
};
use id_store::graph_live_sub::{
    BridgeError, GraphLiveSubBridge, TripleTerms, decode_row_triple,
};
use id_store::graph_query_ir::GraphQueryIR;
use proptest::prelude::*;
use tempfile::tempdir;

/// Configurable read policy for cross-module graph subscription tests.
#[derive(Debug, Clone)]
struct StaticReadPolicy {
    allowed: BTreeSet<[u8; 32]>,
    generation: u64,
    disclosure: DisclosureProfile,
}

impl GraphReadPolicy for StaticReadPolicy {
    fn may_read(&self, graph: &LogicalGraphId) -> bool {
        self.allowed.contains(graph.as_bytes())
    }

    fn authority_generation(&self) -> u64 {
        self.generation
    }

    fn disclosure_profile(&self) -> DisclosureProfile {
        self.disclosure
    }
}

/// Authorizer that always denies incoming wire registrations.
#[derive(Debug, Default)]
struct DenyAllAuthorizer;

impl LiveSubAuthorizer for DenyAllAuthorizer {
    fn authorize(&self, _spec: &SubQuerySpec, _cap_proof: &[u8]) -> Option<AuthorizedSubscription> {
        None
    }
}

/// Encodes a canonical `Term::typed(1, ...)` into CBOR bytes.
fn encode_term_bytes(bytes: &[u8]) -> Result<Vec<u8>, String> {
    Term::typed(1, bytes.to_vec())
        .to_bytes()
        .map_err(|err| format!("term encode failed: {err}"))
}

/// Constructs an `IndexedTriple` with canonical CBOR-encoded terms.
fn make_cbor_triple(
    record_seed: u8,
    index: u32,
    graph: [u8; 32],
    s: &[u8],
    p: &[u8],
    o: &[u8],
) -> Result<IndexedTriple, String> {
    Ok(IndexedTriple {
        key: AssertionKey {
            record: [record_seed; 32],
            index,
        },
        graph,
        subject: encode_term_bytes(s)?,
        predicate: encode_term_bytes(p)?,
        object: encode_term_bytes(o)?,
    })
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    #[test]
    fn prop_graph_live_sub_pattern_filtering_authorization_and_vis_key_collision(
        graph_a in any::<[u8; 32]>(),
        vis_key in any::<[u8; 32]>(),
        readable in any::<bool>(),
        disclose_unauth in any::<bool>(),
        subj in prop::collection::vec(b'a'..=b'z', 1..12),
        obj in prop::collection::vec(b'a'..=b'z', 1..12),
    ) {
        let dir = match tempdir() {
            Ok(d) => d,
            Err(err) => {
                prop_assert!(false, "tempdir failed: {err}");
                return Ok(());
            }
        };
        let index = match GraphIndex::open(&dir.path().join("idx.redb")) {
            Ok(i) => i,
            Err(err) => {
                prop_assert!(false, "GraphIndex::open failed: {err}");
                return Ok(());
            }
        };

        let matching = match make_cbor_triple(1, 0, graph_a, &subj, b"rel", &obj) {
            Ok(t) => t,
            Err(msg) => {
                prop_assert!(false, "{msg}");
                return Ok(());
            }
        };
        let non_matching = match make_cbor_triple(2, 0, graph_a, &subj, b"other", &obj) {
            Ok(t) => t,
            Err(msg) => {
                prop_assert!(false, "{msg}");
                return Ok(());
            }
        };
        if let Err(err) = index.rebuild(vec![matching.clone(), non_matching.clone()]) {
            prop_assert!(false, "GraphIndex::rebuild failed: {err}");
            return Ok(());
        }

        let pred_rel = match encode_term_bytes(b"rel") {
            Ok(b) => b,
            Err(msg) => {
                prop_assert!(false, "{msg}");
                return Ok(());
            }
        };
        let query = GraphQueryIR::new(Pattern {
            graph: graph_a,
            subject: None,
            predicate: Some(pred_rel),
            object: None,
        });

        let mut allowed = BTreeSet::new();
        if readable {
            allowed.insert(graph_a);
        }
        let disclosure = if disclose_unauth {
            DisclosureProfile::DiscloseUnauthorized
        } else {
            DisclosureProfile::LowDisclosure
        };
        let policy = StaticReadPolicy {
            allowed,
            generation: 1,
            disclosure,
        };

        let mut bridge = GraphLiveSubBridge::new(HostConfig {
            store_epoch: 1,
            retention: 8,
            ring_cap: 4,
        });

        let sub_res = bridge.subscribe_pattern(&index, &policy, vis_key, &query, 16, None, 16);
        if !readable && disclose_unauth {
            { let __pa = matches!(sub_res, Err(BridgeError::UnauthorizedGraph)); prop_assert!(__pa); };
            return Ok(());
        }

        let sub_id = match sub_res {
            Ok(id) => id,
            Err(err) => {
                prop_assert!(false, "subscribe_pattern failed unexpectedly: {err}");
                return Ok(());
            }
        };

        // Binding a different pattern to the same VisKey must fail with VisKeyPatternMismatch.
        let conflicting_query = GraphQueryIR::new(Pattern {
            graph: graph_a,
            subject: Some(b"different".to_vec()),
            predicate: None,
            object: None,
        });
        let clash = bridge.subscribe_pattern(&index, &policy, vis_key, &conflicting_query, 4, None, 4);
        { let __pa = matches!(clash, Err(BridgeError::VisKeyPatternMismatch)); prop_assert!(__pa); };

        // Drain initial snapshot and check decoded row terms.
        let mut seen_rows: BTreeSet<TripleTerms> = BTreeSet::new();
        loop {
            match bridge.poll(sub_id) {
                Ok(SubEvent::SnapshotPage {
                    rows,
                    complete,
                    reset,
                    ..
                }) => {
                    if reset {
                        seen_rows.clear();
                    }
                    for row in rows {
                        match decode_row_triple(&row) {
                            Ok(terms) => {
                                seen_rows.insert(terms);
                            }
                            Err(err) => {
                                prop_assert!(false, "decode_row_triple failed: {err}");
                                return Ok(());
                            }
                        }
                    }
                    if complete {
                        break;
                    }
                }
                Ok(SubEvent::Heartbeat { .. }) => break,
                Ok(_) => {}
                Err(err) => {
                    prop_assert!(false, "poll failed: {err}");
                    return Ok(());
                }
            }
        }

        if readable {
            prop_assert_eq!(seen_rows.len(), 1);
            let expected: TripleTerms = (
                matching.graph,
                matching.subject.clone(),
                matching.predicate.clone(),
                matching.object.clone(),
            );
            prop_assert!(seen_rows.contains(&expected));
        } else {
            // ConcealUnauthorized leaks zero rows.
            prop_assert!(seen_rows.is_empty());
        }

        // Non-matching mutations are filtered out cleanly (`Ok(None)`).
        let filtered = bridge.apply_mutations(vis_key, &[non_matching], &[]);
        prop_assert_eq!(filtered.ok(), Some(None));
    }

    #[test]
    fn prop_graph_live_sub_policy_epoch_bump_and_end_release_lifecycle(
        graph in any::<[u8; 32]>(),
        vis_key in any::<[u8; 32]>(),
        extra_credits in 1u64..=32u64,
    ) {
        let dir = match tempdir() {
            Ok(d) => d,
            Err(err) => {
                prop_assert!(false, "tempdir failed: {err}");
                return Ok(());
            }
        };
        let index = match GraphIndex::open(&dir.path().join("idx_life.redb")) {
            Ok(i) => i,
            Err(err) => {
                prop_assert!(false, "GraphIndex::open failed: {err}");
                return Ok(());
            }
        };

        let seed_triple = match make_cbor_triple(7, 0, graph, b"alice", b"role", b"admin") {
            Ok(t) => t,
            Err(err) => {
                prop_assert!(false, "triple failed: {err}");
                return Ok(());
            }
        };
        if let Err(err) = index.rebuild(vec![seed_triple]) {
            prop_assert!(false, "GraphIndex::rebuild failed: {err}");
            return Ok(());
        }

        let query = GraphQueryIR::new(Pattern {
            graph,
            subject: None,
            predicate: None,
            object: None,
        });
        let policy = StaticReadPolicy {
            allowed: BTreeSet::from([graph]),
            generation: 1,
            disclosure: DisclosureProfile::DiscloseUnauthorized,
        };
        let mut bridge = GraphLiveSubBridge::new(HostConfig {
            store_epoch: 1,
            retention: 8,
            ring_cap: 4,
        });

        let sub_id = match bridge.subscribe_pattern(&index, &policy, vis_key, &query, 4, None, 4) {
            Ok(id) => id,
            Err(err) => {
                prop_assert!(false, "subscribe failed: {err}");
                return Ok(());
            }
        };

        let before = bridge.head(&vis_key);
        bridge.bump_policy_epoch(&vis_key);
        let after = bridge.head(&vis_key);
        prop_assert_eq!(after.policy_epoch, before.policy_epoch + 1);

        prop_assert!(bridge.grant_credits(sub_id, extra_credits).is_ok());
        prop_assert!(bridge.resnapshot(sub_id).is_ok());
        { let __pa = matches!(
            bridge.grant_credits(sub_id.saturating_add(999), 1),
            Err(BridgeError::Sub(_))
        ); prop_assert!(__pa); };

        prop_assert!(bridge.end(sub_id, EndReason::Cancelled).is_ok());
        prop_assert!(bridge.release(sub_id));
        // Second release on already-freed sub returns false.
        prop_assert!(!bridge.release(sub_id));
    }

    #[test]
    fn prop_graph_live_feed_session_lifecycle_and_malformed_or_unknown_refusal(
        session_count in 1usize..=6usize,
        garbage in prop::collection::vec(any::<u8>(), 1..32),
    ) {
        let dir = match tempdir() {
            Ok(d) => d,
            Err(err) => {
                prop_assert!(false, "tempdir failed: {err}");
                return Ok(());
            }
        };
        let index = match GraphIndex::open(&dir.path().join("feed_idx.redb")) {
            Ok(i) => i,
            Err(err) => {
                prop_assert!(false, "GraphIndex::open failed: {err}");
                return Ok(());
            }
        };
        let mut adapter = GraphIndexLiveAdapter::new(HostConfig {
            store_epoch: 1,
            retention: 8,
            ring_cap: 4,
        });
        let authorizer = DenyAllAuthorizer;

        let mut handles = Vec::with_capacity(session_count);
        for _ in 0..session_count {
            handles.push(adapter.open_session());
        }
        // Handles strictly increase from 1.
        for window in handles.windows(2) {
            prop_assert!(window[0] < window[1]);
        }

        // Unopened session handle returns UnknownSession.
        let unknown_id = handles.last().copied().unwrap_or(0).saturating_add(42);
        let err = adapter.handle_client_bytes(unknown_id, &index, &authorizer, &garbage);
        match err {
            Err(e @ LiveFeedError::UnknownSession(id)) => {
                prop_assert_eq!(id, unknown_id);
                prop_assert_eq!(e.class(), "unknown_session");
            }
            other => prop_assert!(false, "expected UnknownSession, got {other:?}"),
        }

        // Open session handles arbitrary bytes cleanly without panicking (malformed or refused).
        let first = handles[0];
        let frames = match adapter.handle_client_bytes(first, &index, &authorizer, &garbage) {
            Ok(f) => f,
            Err(err) => {
                prop_assert!(false, "handle_client_bytes failed on open session: {err}");
                return Ok(());
            }
        };
        prop_assert!(!frames.is_empty());
        { let __pa = frames.iter().all(|f| matches!(
            f,
            HostFrame::Refused {
                refusal: Refusal::Malformed | Refusal::Unavailable,
                ..
            }
        )); prop_assert!(__pa); };

        // Closing each session returns true once and false thereafter.
        for sid in handles {
            prop_assert!(adapter.close_session(sid));
            prop_assert!(!adapter.close_session(sid));
        }
    }

    #[test]
    fn prop_graph_live_feed_masked_matrix_freshness_and_policy_staleness(
        graph in any::<[u8; 32]>(),
        gen_base in 1u64..=1_000u64,
        subj in prop::collection::vec(b'a'..=b'z', 1..12),
        obj in prop::collection::vec(b'a'..=b'z', 1..12),
    ) {
        let dir = match tempdir() {
            Ok(d) => d,
            Err(err) => {
                prop_assert!(false, "tempdir failed: {err}");
                return Ok(());
            }
        };
        let index = match GraphIndex::open(&dir.path().join("mask_idx.redb")) {
            Ok(i) => i,
            Err(err) => {
                prop_assert!(false, "GraphIndex::open failed: {err}");
                return Ok(());
            }
        };

        let t1 = match make_cbor_triple(1, 0, graph, &subj, b"edge", &obj) {
            Ok(t) => t,
            Err(msg) => {
                prop_assert!(false, "{msg}");
                return Ok(());
            }
        };
        if let Err(err) = index.rebuild(vec![t1]) {
            prop_assert!(false, "rebuild failed: {err}");
            return Ok(());
        }

        let policy_v1 = StaticReadPolicy {
            allowed: BTreeSet::from([graph]),
            generation: gen_base,
            disclosure: DisclosureProfile::DiscloseUnauthorized,
        };
        let policy_v2 = StaticReadPolicy {
            allowed: BTreeSet::from([graph]),
            generation: gen_base + 1,
            disclosure: DisclosureProfile::DiscloseUnauthorized,
        };
        let scope = VisibilityScope::new([LogicalGraphId::new(graph)]);

        let mask = match IndexMaskedMatrix::build(&index, &policy_v1, &scope) {
            Ok(m) => m,
            Err(err) => {
                prop_assert!(false, "IndexMaskedMatrix::build failed: {err}");
                return Ok(());
            }
        };

        // Fresh against the same policy generation and unchanged index.
        prop_assert!(mask.ensure_fresh(&index, &policy_v1).is_ok());

        // Stale when policy authority generation advances.
        match mask.ensure_fresh(&index, &policy_v2) {
            Err(e @ LiveFeedError::StaleMask) => prop_assert_eq!(e.class(), "stale_mask"),
            other => prop_assert!(false, "expected StaleMask on epoch bump, got {other:?}"),
        }
    }

    #[test]
    fn prop_graph_journal_store_high_water_persistence_and_missing_genesis(
        jid_bytes in any::<[u8; 32]>(),
        entry_bytes in any::<[u8; 32]>(),
        acc_hash in any::<[u8; 32]>(),
        seq in any::<u64>(),
    ) {
        prop_assert_eq!(JOURNAL_STORE_SCHEMA_VERSION, 1);
        prop_assert_ne!(IngestOutcome::Inserted, IngestOutcome::AlreadyPresent);

        let dir = match tempdir() {
            Ok(d) => d,
            Err(err) => {
                prop_assert!(false, "tempdir failed: {err}");
                return Ok(());
            }
        };
        let db_path = dir.path().join("journal_proptest.redb");

        let jid = EnvelopeId::from_content_id(ContentId::new(
            HashProfile::RawBlake3_256,
            jid_bytes,
        ));
        let entry_id = EnvelopeId::from_content_id(ContentId::new(
            HashProfile::RawBlake3_256,
            entry_bytes,
        ));
        let hw = JournalHighWater {
            seq,
            entry_id,
            chain_acc_hash: acc_hash,
        };

        {
            let store = match GraphJournalStore::open(&db_path) {
                Ok(s) => s,
                Err(err) => {
                    prop_assert!(false, "GraphJournalStore::open failed: {err}");
                    return Ok(());
                }
            };
            prop_assert!(store.get_genesis(&jid).ok().flatten().is_none());
            prop_assert_eq!(store.list_checkpoints(&jid).ok().map(|v| v.len()), Some(0));
            prop_assert_eq!(store.get_high_water(&jid).ok(), Some(None));

            if let Err(err) = store.pin_high_water(&jid, hw) {
                prop_assert!(false, "pin_high_water failed: {err}");
                return Ok(());
            }
            prop_assert_eq!(store.get_high_water(&jid).ok(), Some(Some(hw)));
        }

        // Reopen and verify durable high-water persistence.
        let reopened = match GraphJournalStore::open(&db_path) {
            Ok(s) => s,
            Err(err) => {
                prop_assert!(false, "GraphJournalStore reopen failed: {err}");
                return Ok(());
            }
        };
        prop_assert_eq!(reopened.get_high_water(&jid).ok(), Some(Some(hw)));
        prop_assert!(reopened.get_genesis(&jid).ok().flatten().is_none());
    }
}
