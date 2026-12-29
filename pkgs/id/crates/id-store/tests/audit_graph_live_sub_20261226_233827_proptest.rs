//! Property-based audit tests for `id_store::graph_live_sub` (#27695).
//!
//! Producer batch `id-store-audit-graph-live-sub-20261226-233827-v1`.
//! Validates row triple encoding/decoding and corruption handling, read-policy
//! disclosure profiles and `VisKey` pattern binding conflicts, initial seed
//! pattern filtering against an oracle, multi-support assertion/withdrawal
//! tracking in `apply_mutations`, `bump_policy_epoch` gap-reset/resnapshot
//! recovery, and subscription `end`/`release` lifecycle errors.

use std::collections::BTreeSet;

use id_core::graph::live_sub::{DeltaOp, EndReason, HostConfig, Row, SubEvent};
use id_core::graph::query::{DisclosureProfile, GraphReadPolicy};
use id_core::signed_envelope::LogicalGraphId;
use id_store::graph_index::{AssertionKey, GraphIndex, IndexedTriple, Pattern};
use id_store::graph_live_sub::{BridgeError, GraphLiveSubBridge, TripleTerms, decode_row_triple};
use id_store::graph_query_ir::GraphQueryIR;
use proptest::prelude::*;
use tempfile::tempdir;

#[derive(Debug, Clone, Copy)]
struct TestPolicy {
    readable: bool,
    generation: u64,
    disclosure: DisclosureProfile,
}

impl GraphReadPolicy for TestPolicy {
    fn may_read(&self, _graph: &LogicalGraphId) -> bool {
        self.readable
    }

    fn authority_generation(&self) -> u64 {
        self.generation
    }

    fn disclosure_profile(&self) -> DisclosureProfile {
        self.disclosure
    }
}

fn open_index(
    rows: impl IntoIterator<Item = IndexedTriple>,
) -> Result<(tempfile::TempDir, GraphIndex), TestCaseError> {
    let dir = tempdir().map_err(|err| TestCaseError::fail(format!("tempdir failed: {err}")))?;
    let path = dir.path().join("live_sub.redb");
    let index = GraphIndex::open(&path)
        .map_err(|err| TestCaseError::fail(format!("GraphIndex::open failed: {err}")))?;
    index
        .rebuild(rows)
        .map_err(|err| TestCaseError::fail(format!("GraphIndex::rebuild failed: {err}")))?;
    Ok((dir, index))
}

fn make_triple(
    record_id: u16,
    index: u32,
    graph: [u8; 32],
    subject: &[u8],
    predicate: &[u8],
    object: &[u8],
) -> IndexedTriple {
    let mut record = [0_u8; 32];
    let bytes = record_id.to_be_bytes();
    record[0] = bytes[0];
    record[1] = bytes[1];
    IndexedTriple {
        key: AssertionKey { record, index },
        graph,
        subject: subject.to_vec(),
        predicate: predicate.to_vec(),
        object: object.to_vec(),
    }
}

fn default_host_config() -> HostConfig {
    HostConfig {
        store_epoch: 1,
        retention: 8,
        ring_cap: 8,
    }
}

fn drain_view(
    bridge: &mut GraphLiveSubBridge,
    sub_id: u64,
    state: &mut BTreeSet<TripleTerms>,
) -> Result<bool, TestCaseError> {
    let mut saw_gap_reset = false;
    for _ in 0..256 {
        let ev = bridge
            .poll(sub_id)
            .map_err(|err| TestCaseError::fail(format!("poll failed: {err}")))?;
        match ev {
            SubEvent::SnapshotPage {
                rows,
                complete,
                reset,
                ..
            } => {
                if reset {
                    state.clear();
                }
                for row in rows {
                    let terms = decode_row_triple(&row)
                        .map_err(|err| TestCaseError::fail(format!("decode_row_triple: {err}")))?;
                    state.insert(terms);
                }
                if complete {
                    return Ok(saw_gap_reset);
                }
            }
            SubEvent::Delta { batch, .. } => {
                for op in &batch.ops {
                    match op {
                        DeltaOp::Insert { key, .. } => {
                            let terms: TripleTerms = postcard::from_bytes(key).map_err(|err| {
                                TestCaseError::fail(format!("delta insert decode: {err}"))
                            })?;
                            state.insert(terms);
                        }
                        DeltaOp::Retract { key, .. } => {
                            let terms: TripleTerms = postcard::from_bytes(key).map_err(|err| {
                                TestCaseError::fail(format!("delta retract decode: {err}"))
                            })?;
                            state.remove(&terms);
                        }
                        DeltaOp::Update { .. } => {}
                    }
                }
            }
            SubEvent::GapReset { .. } => {
                saw_gap_reset = true;
                state.clear();
                bridge
                    .resnapshot(sub_id)
                    .map_err(|err| TestCaseError::fail(format!("resnapshot failed: {err}")))?;
            }
            SubEvent::Stalled { .. } => {
                bridge
                    .grant_credits(sub_id, 16)
                    .map_err(|err| TestCaseError::fail(format!("grant_credits failed: {err}")))?;
            }
            SubEvent::Heartbeat { .. } | SubEvent::Resumed { .. } | SubEvent::Terminated { .. } => {
                return Ok(saw_gap_reset);
            }
        }
    }
    Err(TestCaseError::fail("drain_view exceeded step bound"))
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn prop_decode_row_triple_roundtrips_and_rejects_empty(
        graph in any::<[u8; 32]>(),
        subject in proptest::collection::vec(any::<u8>(), 0..=24),
        predicate in proptest::collection::vec(any::<u8>(), 0..=24),
        object in proptest::collection::vec(any::<u8>(), 0..=24),
    ) {
        let terms: TripleTerms = (graph, subject, predicate, object);
        let bytes = postcard::to_allocvec(&terms)
            .map_err(|err| TestCaseError::fail(format!("postcard encode failed: {err}")))?;
        let row = Row {
            key: bytes.clone(),
            value: bytes,
            support: Vec::new(),
        };
        let decoded = decode_row_triple(&row)
            .map_err(|err| TestCaseError::fail(format!("decode_row_triple failed: {err}")))?;
        prop_assert_eq!(decoded, terms);

        let empty_row = Row {
            key: Vec::new(),
            value: Vec::new(),
            support: Vec::new(),
        };
        prop_assert!(matches!(
            decode_row_triple(&empty_row),
            Err(BridgeError::CorruptRow)
        ));
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(16))]

    #[test]
    fn prop_subscribe_policy_disclosure_and_vis_key_pattern_mismatch(
        graph in any::<[u8; 32]>(),
        vis_key in any::<[u8; 32]>(),
        vis_low in any::<[u8; 32]>(),
        pred_a in proptest::collection::vec(any::<u8>(), 1..=12),
        pred_b in proptest::collection::vec(any::<u8>(), 1..=12),
    ) {
        prop_assume!(pred_a != pred_b);
        prop_assume!(vis_key != vis_low);

        let initial = [make_triple(1, 0, graph, b"s1", &pred_a, b"o1")];
        let (_dir, index) = open_index(initial)?;

        let query_a = GraphQueryIR::new(Pattern {
            graph,
            subject: None,
            predicate: Some(pred_a),
            object: None,
        });
        let query_b = GraphQueryIR::new(Pattern {
            graph,
            subject: None,
            predicate: Some(pred_b),
            object: None,
        });

        let mut bridge = GraphLiveSubBridge::new(default_host_config());

        // Unauthorized under DiscloseUnauthorized fails with UnauthorizedGraph.
        let deny_disclose = TestPolicy {
            readable: false,
            generation: 1,
            disclosure: DisclosureProfile::DiscloseUnauthorized,
        };
        prop_assert!(matches!(
            bridge.subscribe_pattern(&index, &deny_disclose, vis_key, &query_a, 8, None, 8),
            Err(BridgeError::UnauthorizedGraph)
        ));

        // Unauthorized under LowDisclosure succeeds with an empty view.
        let deny_low = TestPolicy {
            readable: false,
            generation: 1,
            disclosure: DisclosureProfile::LowDisclosure,
        };
        let sub_low = bridge
            .subscribe_pattern(&index, &deny_low, vis_low, &query_a, 8, None, 8)
            .map_err(|err| TestCaseError::fail(format!("LowDisclosure subscribe failed: {err}")))?;
        let mut low_state = BTreeSet::new();
        drain_view(&mut bridge, sub_low, &mut low_state)?;
        prop_assert!(low_state.is_empty());

        // Authorized subscribe binds vis_key to query_a; conflicting pattern is rejected.
        let allow = TestPolicy {
            readable: true,
            generation: 1,
            disclosure: DisclosureProfile::DiscloseUnauthorized,
        };
        let _sub_a1 = bridge
            .subscribe_pattern(&index, &allow, vis_key, &query_a, 8, None, 8)
            .map_err(|err| TestCaseError::fail(format!("subscribe A1 failed: {err}")))?;
        prop_assert!(matches!(
            bridge.subscribe_pattern(&index, &allow, vis_key, &query_b, 8, None, 8),
            Err(BridgeError::VisKeyPatternMismatch)
        ));
        // Same pattern on same vis_key is allowed.
        let _sub_a2 = bridge
            .subscribe_pattern(&index, &allow, vis_key, &query_a, 8, None, 8)
            .map_err(|err| TestCaseError::fail(format!("subscribe A2 failed: {err}")))?;
    }

    #[test]
    fn prop_initial_seed_and_pattern_filtering_matches_oracle(
        g_match in any::<[u8; 32]>(),
        g_other in any::<[u8; 32]>(),
        vis_key in any::<[u8; 32]>(),
        items in proptest::collection::vec((any::<bool>(), any::<bool>(), 0_u8..=31), 1..=12),
        page_rows in 1_usize..=4,
    ) {
        prop_assume!(g_match != g_other);

        let mut triples = Vec::new();
        let mut expected: BTreeSet<TripleTerms> = BTreeSet::new();
        for (i, (use_match_graph, use_match_pred, obj_byte)) in items.iter().enumerate() {
            let rec_id = u16::try_from(i + 1).unwrap_or(u16::MAX);
            let g = if *use_match_graph { g_match } else { g_other };
            let p: &[u8] = if *use_match_pred { b"want" } else { b"skip" };
            let s = [u8::try_from(i).unwrap_or(0)];
            let o = [*obj_byte];
            triples.push(make_triple(rec_id, 0, g, &s, p, &o));
            if *use_match_graph && *use_match_pred {
                expected.insert((g, s.to_vec(), p.to_vec(), o.to_vec()));
            }
        }

        let (_dir, index) = open_index(triples)?;
        let query = GraphQueryIR::new(Pattern {
            graph: g_match,
            subject: None,
            predicate: Some(b"want".to_vec()),
            object: None,
        });
        let allow = TestPolicy {
            readable: true,
            generation: 1,
            disclosure: DisclosureProfile::DiscloseUnauthorized,
        };
        let mut bridge = GraphLiveSubBridge::new(default_host_config());
        let sub = bridge
            .subscribe_pattern(&index, &allow, vis_key, &query, 64, None, page_rows)
            .map_err(|err| TestCaseError::fail(format!("subscribe failed: {err}")))?;

        let mut view = BTreeSet::new();
        drain_view(&mut bridge, sub, &mut view)?;
        prop_assert_eq!(view, expected);
    }

    #[test]
    fn prop_apply_mutations_filters_and_tracks_multi_support(
        graph in any::<[u8; 32]>(),
        other_graph in any::<[u8; 32]>(),
        vis_key in any::<[u8; 32]>(),
        unknown_vis in any::<[u8; 32]>(),
        subject in proptest::collection::vec(any::<u8>(), 1..=12),
        object in proptest::collection::vec(any::<u8>(), 1..=12),
    ) {
        prop_assume!(graph != other_graph);
        prop_assume!(vis_key != unknown_vis);

        let (_dir, index) = open_index([])?;
        let query = GraphQueryIR::new(Pattern {
            graph,
            subject: None,
            predicate: Some(b"tag".to_vec()),
            object: None,
        });
        let allow = TestPolicy {
            readable: true,
            generation: 1,
            disclosure: DisclosureProfile::DiscloseUnauthorized,
        };

        let mut bridge = GraphLiveSubBridge::new(default_host_config());
        // Unknown vis_key is a clean no-op.
        let t_match_1 = make_triple(1, 0, graph, &subject, b"tag", &object);
        let t_match_2 = make_triple(2, 0, graph, &subject, b"tag", &object);
        let t_noise = make_triple(3, 0, other_graph, &subject, b"tag", &object);

        let noop_unknown = bridge
            .apply_mutations(unknown_vis, std::slice::from_ref(&t_match_1), &[])
            .map_err(|err| TestCaseError::fail(format!("unknown vis_key failed: {err}")))?;
        prop_assert!(noop_unknown.is_none());

        let sub = bridge
            .subscribe_pattern(&index, &allow, vis_key, &query, 32, None, 8)
            .map_err(|err| TestCaseError::fail(format!("subscribe failed: {err}")))?;
        let mut view = BTreeSet::new();
        drain_view(&mut bridge, sub, &mut view)?;
        prop_assert!(view.is_empty());

        let head_before = bridge.head(&vis_key);
        let noise_res = bridge
            .apply_mutations(vis_key, std::slice::from_ref(&t_noise), &[])
            .map_err(|err| TestCaseError::fail(format!("noise mutation failed: {err}")))?;
        prop_assert!(noise_res.is_none());
        prop_assert_eq!(bridge.head(&vis_key), head_before);

        // Assert two independent supports for the same triple.
        let wm1 = bridge
            .apply_mutations(vis_key, &[t_match_1.clone(), t_match_2.clone()], &[])
            .map_err(|err| TestCaseError::fail(format!("assert supports failed: {err}")))?;
        prop_assert!(wm1.is_some());
        drain_view(&mut bridge, sub, &mut view)?;
        let expected_term: TripleTerms = (graph, subject, b"tag".to_vec(), object);
        prop_assert!(view.contains(&expected_term));

        // Withdraw only first support: triple remains visible.
        let _ = bridge
            .apply_mutations(vis_key, &[], std::slice::from_ref(&t_match_1))
            .map_err(|err| TestCaseError::fail(format!("withdraw 1 failed: {err}")))?;
        drain_view(&mut bridge, sub, &mut view)?;
        prop_assert!(view.contains(&expected_term));

        // Withdraw second support: triple is retracted.
        let _ = bridge
            .apply_mutations(vis_key, &[], std::slice::from_ref(&t_match_2))
            .map_err(|err| TestCaseError::fail(format!("withdraw 2 failed: {err}")))?;
        drain_view(&mut bridge, sub, &mut view)?;
        prop_assert!(!view.contains(&expected_term));
    }

    #[test]
    fn prop_bump_policy_epoch_and_end_release_lifecycle(
        graph in any::<[u8; 32]>(),
        vis_key in any::<[u8; 32]>(),
        unknown_sub in 10_000_u64..=100_000,
    ) {
        let initial = [make_triple(1, 0, graph, b"s", b"p", b"o")];
        let (_dir, index) = open_index(initial)?;
        let query = GraphQueryIR::new(Pattern {
            graph,
            subject: None,
            predicate: None,
            object: None,
        });
        let allow = TestPolicy {
            readable: true,
            generation: 1,
            disclosure: DisclosureProfile::DiscloseUnauthorized,
        };
        let mut bridge = GraphLiveSubBridge::new(default_host_config());
        let sub = bridge
            .subscribe_pattern(&index, &allow, vis_key, &query, 32, None, 8)
            .map_err(|err| TestCaseError::fail(format!("subscribe failed: {err}")))?;

        let mut view = BTreeSet::new();
        let initial_gap = drain_view(&mut bridge, sub, &mut view)?;
        prop_assert!(!initial_gap);
        prop_assert_eq!(view.len(), 1);

        // Bumping policy epoch triggers GapReset and clean resnapshot recovery.
        bridge.bump_policy_epoch(&vis_key);
        let saw_gap = drain_view(&mut bridge, sub, &mut view)?;
        prop_assert!(saw_gap);
        prop_assert_eq!(view.len(), 1);

        // End and release lifecycle.
        bridge
            .end(sub, EndReason::Cancelled)
            .map_err(|err| TestCaseError::fail(format!("end failed: {err}")))?;
        prop_assert!(bridge.release(sub));
        prop_assert!(!bridge.release(sub));

        // Unknown sub IDs return BridgeError::Sub(_).
        prop_assert!(matches!(bridge.poll(unknown_sub), Err(BridgeError::Sub(_))));
        prop_assert!(matches!(
            bridge.grant_credits(unknown_sub, 4),
            Err(BridgeError::Sub(_))
        ));
        prop_assert!(matches!(
            bridge.resnapshot(unknown_sub),
            Err(BridgeError::Sub(_))
        ));
        prop_assert!(matches!(
            bridge.end(unknown_sub, EndReason::Revoked),
            Err(BridgeError::Sub(_))
        ));
    }
}
