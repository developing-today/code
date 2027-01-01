//! Property-based tests for `id_store::graph_live_sub` invariants.

use std::collections::BTreeSet;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};

use id_core::graph::live_sub::{DeltaOp, EndReason, GapReason, HostConfig, SubEvent};
use id_core::graph::query::{DisclosureProfile, GraphReadPolicy};
use id_core::signed_envelope::LogicalGraphId;
use id_store::graph_index::{AssertionKey, GraphIndex, IndexedTriple, Pattern};
use id_store::graph_live_sub::{BridgeError, GraphLiveSubBridge, TripleTerms, decode_row_triple};
use id_store::graph_query_ir::GraphQueryIR;
use proptest::prelude::*;

static NEXT_TEMP_ID: AtomicU64 = AtomicU64::new(0);

struct StaticPolicy {
    readable: bool,
    disclosure: DisclosureProfile,
}

impl GraphReadPolicy for StaticPolicy {
    fn may_read(&self, _graph: &LogicalGraphId) -> bool {
        self.readable
    }

    fn authority_generation(&self) -> u64 {
        1
    }

    fn disclosure_profile(&self) -> DisclosureProfile {
        self.disclosure
    }
}

struct TempIndexGuard {
    path: PathBuf,
}

impl TempIndexGuard {
    fn new() -> Self {
        let seq = NEXT_TEMP_ID.fetch_add(1, Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!(
            "id-store-audit-graph-live-sub-144943-{}-{seq}.redb",
            std::process::id()
        ));
        Self { path }
    }
}

impl Drop for TempIndexGuard {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.path);
    }
}

fn make_triple(
    rec: u8,
    idx: u32,
    graph: [u8; 32],
    subject: Vec<u8>,
    predicate: Vec<u8>,
    object: Vec<u8>,
) -> IndexedTriple {
    IndexedTriple {
        key: AssertionKey {
            record: [rec; 32],
            index: idx,
        },
        graph,
        subject,
        predicate,
        object,
    }
}

fn default_host_config() -> HostConfig {
    HostConfig {
        store_epoch: 1,
        retention: 16,
        ring_cap: 8,
    }
}

fn drain_view(
    bridge: &mut GraphLiveSubBridge,
    sub_id: u64,
    state: &mut BTreeSet<TripleTerms>,
) -> Result<(), TestCaseError> {
    for _ in 0..64 {
        let event = match bridge.poll(sub_id) {
            Ok(ev) => ev,
            Err(err) => return Err(TestCaseError::fail(format!("poll failed: {err}"))),
        };
        match event {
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
                    let terms = match decode_row_triple(&row) {
                        Ok(decoded) => decoded,
                        Err(err) => {
                            return Err(TestCaseError::fail(format!(
                                "decode_row_triple failed: {err}"
                            )));
                        }
                    };
                    state.insert(terms);
                }
                if complete {
                    return Ok(());
                }
            }
            SubEvent::Delta { batch, .. } => {
                for op in &batch.ops {
                    match op {
                        DeltaOp::Insert { key, .. } => {
                            let terms: TripleTerms = match postcard::from_bytes(key) {
                                Ok(decoded) => decoded,
                                Err(err) => {
                                    return Err(TestCaseError::fail(format!(
                                        "delta insert decode failed: {err}"
                                    )));
                                }
                            };
                            state.insert(terms);
                        }
                        DeltaOp::Retract { key, .. } => {
                            let terms: TripleTerms = match postcard::from_bytes(key) {
                                Ok(decoded) => decoded,
                                Err(err) => {
                                    return Err(TestCaseError::fail(format!(
                                        "delta retract decode failed: {err}"
                                    )));
                                }
                            };
                            state.remove(&terms);
                        }
                        DeltaOp::Update { .. } => {}
                    }
                }
            }
            SubEvent::GapReset { .. } => {
                state.clear();
                if let Err(err) = bridge.resnapshot(sub_id) {
                    return Err(TestCaseError::fail(format!("resnapshot failed: {err}")));
                }
            }
            SubEvent::Stalled { .. } => {
                if let Err(err) = bridge.grant_credits(sub_id, 8) {
                    return Err(TestCaseError::fail(format!("grant_credits failed: {err}")));
                }
            }
            SubEvent::Heartbeat { .. } | SubEvent::Resumed { .. } | SubEvent::Terminated { .. } => {
                return Ok(());
            }
        }
    }
    Err(TestCaseError::fail("drain_view exceeded step bound"))
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(24))]

    #[test]
    fn decode_row_triple_round_trips_seeded_row_and_rejects_corrupt_key(
        graph in any::<[u8; 32]>(),
        vis_key in any::<[u8; 32]>(),
        subject in prop::collection::vec(any::<u8>(), 1..24),
        predicate in prop::collection::vec(any::<u8>(), 1..24),
        object in prop::collection::vec(any::<u8>(), 1..24),
    ) {
        let guard = TempIndexGuard::new();
        let index = match GraphIndex::open(&guard.path) {
            Ok(idx) => idx,
            Err(err) => return Err(TestCaseError::fail(format!("open failed: {err}"))),
        };
        let item = make_triple(1, 0, graph, subject.clone(), predicate.clone(), object.clone());
        if let Err(err) = index.rebuild(vec![item]) {
            return Err(TestCaseError::fail(format!("rebuild failed: {err}")));
        }

        let query = GraphQueryIR::new(Pattern {
            graph,
            subject: None,
            predicate: Some(predicate.clone()),
            object: None,
        });
        let policy = StaticPolicy {
            readable: true,
            disclosure: DisclosureProfile::DiscloseUnauthorized,
        };
        let mut bridge = GraphLiveSubBridge::new(default_host_config());
        let sub_id = match bridge.subscribe_pattern(&index, &policy, vis_key, &query, 4, None, 4) {
            Ok(id) => id,
            Err(err) => return Err(TestCaseError::fail(format!("subscribe failed: {err}"))),
        };

        let event = match bridge.poll(sub_id) {
            Ok(ev) => ev,
            Err(err) => return Err(TestCaseError::fail(format!("poll failed: {err}"))),
        };
        let SubEvent::SnapshotPage { mut rows, .. } = event else {
            return Err(TestCaseError::fail(format!("expected SnapshotPage, got {event:?}")));
        };
        prop_assert_eq!(rows.len(), 1);
        let Some(mut row) = rows.pop() else {
            return Err(TestCaseError::fail("expected one row in SnapshotPage"));
        };
        let decoded = match decode_row_triple(&row) {
            Ok(terms) => terms,
            Err(err) => return Err(TestCaseError::fail(format!("decode failed: {err}"))),
        };
        prop_assert_eq!(decoded, (graph, subject, predicate, object));

        row.key.clear();
        let corrupt = decode_row_triple(&row);
        prop_assert!(
            matches!(corrupt, Err(BridgeError::CorruptRow)),
            "expected CorruptRow, got {:?}",
            corrupt
        );
    }

    #[test]
    fn vis_key_pattern_mismatch_is_rejected_while_identical_pattern_reuses_view(
        graph in any::<[u8; 32]>(),
        vis_key in any::<[u8; 32]>(),
        subj_a in prop::collection::vec(any::<u8>(), 1..16),
    ) {
        let mut subj_b = subj_a.clone();
        subj_b.push(0x42);

        let guard = TempIndexGuard::new();
        let index = match GraphIndex::open(&guard.path) {
            Ok(idx) => idx,
            Err(err) => return Err(TestCaseError::fail(format!("open failed: {err}"))),
        };
        if let Err(err) = index.rebuild(Vec::new()) {
            return Err(TestCaseError::fail(format!("rebuild failed: {err}")));
        }

        let policy = StaticPolicy {
            readable: true,
            disclosure: DisclosureProfile::DiscloseUnauthorized,
        };
        let query_a = GraphQueryIR::new(Pattern {
            graph,
            subject: Some(subj_a),
            predicate: None,
            object: None,
        });
        let query_b = GraphQueryIR::new(Pattern {
            graph,
            subject: Some(subj_b),
            predicate: None,
            object: None,
        });

        let mut bridge = GraphLiveSubBridge::new(default_host_config());
        let sub_1 = match bridge.subscribe_pattern(&index, &policy, vis_key, &query_a, 4, None, 4) {
            Ok(id) => id,
            Err(err) => return Err(TestCaseError::fail(format!("first subscribe failed: {err}"))),
        };
        let sub_2 = match bridge.subscribe_pattern(&index, &policy, vis_key, &query_a, 4, None, 4) {
            Ok(id) => id,
            Err(err) => return Err(TestCaseError::fail(format!("second subscribe failed: {err}"))),
        };
        prop_assert_ne!(sub_1, sub_2);

        let mismatch = bridge.subscribe_pattern(&index, &policy, vis_key, &query_b, 4, None, 4);
        prop_assert!(
            matches!(mismatch, Err(BridgeError::VisKeyPatternMismatch)),
            "expected VisKeyPatternMismatch, got {:?}",
            mismatch
        );
    }

    #[test]
    fn unauthorized_graph_fails_closed_under_disclose_unauthorized(
        graph in any::<[u8; 32]>(),
        vis_key in any::<[u8; 32]>(),
    ) {
        let guard = TempIndexGuard::new();
        let index = match GraphIndex::open(&guard.path) {
            Ok(idx) => idx,
            Err(err) => return Err(TestCaseError::fail(format!("open failed: {err}"))),
        };
        if let Err(err) = index.rebuild(Vec::new()) {
            return Err(TestCaseError::fail(format!("rebuild failed: {err}")));
        }

        let denied = StaticPolicy {
            readable: false,
            disclosure: DisclosureProfile::DiscloseUnauthorized,
        };
        let query = GraphQueryIR::new(Pattern {
            graph,
            subject: None,
            predicate: None,
            object: None,
        });
        let mut bridge = GraphLiveSubBridge::new(default_host_config());
        let before_head = bridge.head(&vis_key);
        let res = bridge.subscribe_pattern(&index, &denied, vis_key, &query, 4, None, 4);
        prop_assert!(
            matches!(res, Err(BridgeError::UnauthorizedGraph)),
            "expected UnauthorizedGraph, got {:?}",
            res
        );
        prop_assert_eq!(bridge.head(&vis_key), before_head);
    }

    #[test]
    fn apply_mutations_ignores_unregistered_vis_key_and_non_matching_triples(
        graph in any::<[u8; 32]>(),
        vis_key in any::<[u8; 32]>(),
        unregistered_vis in any::<[u8; 32]>(),
        pred_a in prop::collection::vec(any::<u8>(), 1..12),
        subj in prop::collection::vec(any::<u8>(), 1..12),
        obj in prop::collection::vec(any::<u8>(), 1..12),
    ) {
        prop_assume!(vis_key != unregistered_vis);

        let guard = TempIndexGuard::new();
        let index = match GraphIndex::open(&guard.path) {
            Ok(idx) => idx,
            Err(err) => return Err(TestCaseError::fail(format!("open failed: {err}"))),
        };
        if let Err(err) = index.rebuild(Vec::new()) {
            return Err(TestCaseError::fail(format!("rebuild failed: {err}")));
        }

        let policy = StaticPolicy {
            readable: true,
            disclosure: DisclosureProfile::DiscloseUnauthorized,
        };
        let query = GraphQueryIR::new(Pattern {
            graph,
            subject: None,
            predicate: Some(pred_a.clone()),
            object: None,
        });
        let mut bridge = GraphLiveSubBridge::new(default_host_config());
        let _sub_id = match bridge.subscribe_pattern(&index, &policy, vis_key, &query, 4, None, 4) {
            Ok(id) => id,
            Err(err) => return Err(TestCaseError::fail(format!("subscribe failed: {err}"))),
        };

        let matching = make_triple(1, 0, graph, subj.clone(), pred_a.clone(), obj.clone());
        let unreg_res = bridge.apply_mutations(unregistered_vis, &[matching], &[]);
        prop_assert!(
            matches!(unreg_res, Ok(None)),
            "expected Ok(None) for unregistered vis_key, got {:?}",
            unreg_res
        );

        let mut other_graph = graph;
        other_graph[0] ^= 0xFF;
        let mut other_pred = pred_a;
        other_pred.push(0x99);

        let wrong_graph = make_triple(2, 0, other_graph, subj.clone(), other_pred.clone(), obj.clone());
        let wrong_pred = make_triple(3, 0, graph, subj, other_pred, obj);
        let head_before = bridge.head(&vis_key);
        let filtered_res = bridge.apply_mutations(vis_key, &[wrong_graph, wrong_pred], &[]);
        prop_assert!(
            matches!(filtered_res, Ok(None)),
            "expected Ok(None) for filtered triples, got {:?}",
            filtered_res
        );
        prop_assert_eq!(bridge.head(&vis_key), head_before);
    }

    #[test]
    fn multi_support_withdrawal_retains_row_until_final_support_removed(
        graph in any::<[u8; 32]>(),
        vis_key in any::<[u8; 32]>(),
        subject in prop::collection::vec(any::<u8>(), 1..16),
        predicate in prop::collection::vec(any::<u8>(), 1..16),
        object in prop::collection::vec(any::<u8>(), 1..16),
        support_count in 2u8..=5u8,
    ) {
        let guard = TempIndexGuard::new();
        let index = match GraphIndex::open(&guard.path) {
            Ok(idx) => idx,
            Err(err) => return Err(TestCaseError::fail(format!("open failed: {err}"))),
        };
        let initial: Vec<IndexedTriple> = (1u8..=support_count)
            .map(|rec| make_triple(rec, 0, graph, subject.clone(), predicate.clone(), object.clone()))
            .collect();
        if let Err(err) = index.rebuild(initial.clone()) {
            return Err(TestCaseError::fail(format!("rebuild failed: {err}")));
        }

        let policy = StaticPolicy {
            readable: true,
            disclosure: DisclosureProfile::DiscloseUnauthorized,
        };
        let query = GraphQueryIR::new(Pattern {
            graph,
            subject: None,
            predicate: Some(predicate.clone()),
            object: None,
        });
        let mut bridge = GraphLiveSubBridge::new(default_host_config());
        let sub_id = match bridge.subscribe_pattern(&index, &policy, vis_key, &query, 16, None, 8) {
            Ok(id) => id,
            Err(err) => return Err(TestCaseError::fail(format!("subscribe failed: {err}"))),
        };

        let mut view = BTreeSet::new();
        drain_view(&mut bridge, sub_id, &mut view)?;
        let expected_terms: TripleTerms = (graph, subject, predicate, object);
        prop_assert_eq!(view.len(), 1);
        prop_assert!(view.contains(&expected_terms));

        for triple in initial.iter().take(usize::from(support_count.saturating_sub(1))) {
            if let Err(err) = bridge.apply_mutations(vis_key, &[], std::slice::from_ref(triple)) {
                return Err(TestCaseError::fail(format!("partial withdraw failed: {err}")));
            }
            drain_view(&mut bridge, sub_id, &mut view)?;
            prop_assert!(
                view.contains(&expected_terms),
                "row retracted before final support was withdrawn"
            );
        }

        if let Some(last) = initial.last() {
            if let Err(err) = bridge.apply_mutations(vis_key, &[], std::slice::from_ref(last)) {
                return Err(TestCaseError::fail(format!("final withdraw failed: {err}")));
            }
            drain_view(&mut bridge, sub_id, &mut view)?;
            prop_assert!(view.is_empty(), "row remained visible after final support withdrawal");
        }
    }

    #[test]
    fn bump_policy_epoch_and_end_release_lifecycle_invariants(
        graph in any::<[u8; 32]>(),
        vis_key in any::<[u8; 32]>(),
    ) {
        let guard = TempIndexGuard::new();
        let index = match GraphIndex::open(&guard.path) {
            Ok(idx) => idx,
            Err(err) => return Err(TestCaseError::fail(format!("open failed: {err}"))),
        };
        if let Err(err) = index.rebuild(Vec::new()) {
            return Err(TestCaseError::fail(format!("rebuild failed: {err}")));
        }

        let policy = StaticPolicy {
            readable: true,
            disclosure: DisclosureProfile::DiscloseUnauthorized,
        };
        let query = GraphQueryIR::new(Pattern {
            graph,
            subject: None,
            predicate: None,
            object: None,
        });
        let mut bridge = GraphLiveSubBridge::new(default_host_config());
        let sub_id = match bridge.subscribe_pattern(&index, &policy, vis_key, &query, 8, None, 4) {
            Ok(id) => id,
            Err(err) => return Err(TestCaseError::fail(format!("subscribe failed: {err}"))),
        };

        let mut view = BTreeSet::new();
        drain_view(&mut bridge, sub_id, &mut view)?;

        bridge.bump_policy_epoch(&vis_key);
        let gap_event = bridge.poll(sub_id);
        prop_assert!(
            matches!(
                gap_event,
                Ok(SubEvent::GapReset {
                    reason: GapReason::PolicyEpoch
                })
            ),
            "expected GapReset(PolicyEpoch), got {:?}",
            gap_event
        );
        if let Err(err) = bridge.resnapshot(sub_id) {
            return Err(TestCaseError::fail(format!("resnapshot failed: {err}")));
        }
        drain_view(&mut bridge, sub_id, &mut view)?;

        if let Err(err) = bridge.end(sub_id, EndReason::Cancelled) {
            return Err(TestCaseError::fail(format!("end failed: {err}")));
        }
        prop_assert!(bridge.release(sub_id));
        prop_assert!(!bridge.release(sub_id));
        prop_assert!(matches!(bridge.poll(sub_id), Err(BridgeError::Sub(_))));
        prop_assert!(matches!(
            bridge.grant_credits(sub_id, 1),
            Err(BridgeError::Sub(_))
        ));
    }
}
