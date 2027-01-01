//! Property-based audit tests for `id_store::graph_live_sub` (run 194740).
//!
//! Covers `decode_row_triple` corruption handling, `GraphReadPolicy`
//! disclosure profiles (`DiscloseUnauthorized` vs. `HideAsEmpty`),
//! `VisKey` pattern conflict rejection, pattern-filtered seeding and
//! multi-support withdrawal refcounting, and policy-epoch resnapshot /
//! end / release lifecycle invariants.

use std::collections::BTreeSet;

use id_core::graph::live_sub::{DeltaOp, EndReason, HostConfig, Row, SubEvent};
use id_core::graph::query::{DisclosureProfile, GraphReadPolicy};
use id_core::signed_envelope::LogicalGraphId;
use id_store::graph_index::{AssertionKey, GraphIndex, IndexedTriple, Pattern};
use id_store::graph_live_sub::{BridgeError, GraphLiveSubBridge, TripleTerms, decode_row_triple};
use id_store::graph_query_ir::GraphQueryIR;
use proptest::prelude::*;
use tempfile::tempdir;

struct StaticPolicy {
    readable: bool,
    generation: u64,
    disclosure: DisclosureProfile,
}

impl GraphReadPolicy for StaticPolicy {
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

fn make_triple(
    rec: u8,
    idx: u32,
    graph: [u8; 32],
    subject: &[u8],
    predicate: &[u8],
    object: &[u8],
) -> IndexedTriple {
    IndexedTriple {
        key: AssertionKey {
            record: [rec; 32],
            index: idx,
        },
        graph,
        subject: subject.to_vec(),
        predicate: predicate.to_vec(),
        object: object.to_vec(),
    }
}

fn drain_view(
    bridge: &mut GraphLiveSubBridge,
    sub_id: u64,
    state: &mut BTreeSet<TripleTerms>,
) -> Result<(), TestCaseError> {
    for _ in 0..64 {
        let Ok(event) = bridge.poll(sub_id) else {
            return Err(TestCaseError::fail("poll failed on active subscription"));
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
                    let Ok(terms) = decode_row_triple(&row) else {
                        return Err(TestCaseError::fail("decode_row_triple failed"));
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
                            let Ok(terms) = postcard::from_bytes::<TripleTerms>(key) else {
                                return Err(TestCaseError::fail("delta insert decode failed"));
                            };
                            state.insert(terms);
                        }
                        DeltaOp::Retract { key, .. } => {
                            let Ok(terms) = postcard::from_bytes::<TripleTerms>(key) else {
                                return Err(TestCaseError::fail("delta retract decode failed"));
                            };
                            state.remove(&terms);
                        }
                        DeltaOp::Update { .. } => {}
                    }
                }
            }
            SubEvent::GapReset { .. } => {
                state.clear();
                if bridge.resnapshot(sub_id).is_err() {
                    return Err(TestCaseError::fail("resnapshot failed"));
                }
            }
            SubEvent::Stalled { .. } => {
                if bridge.grant_credits(sub_id, 16).is_err() {
                    return Err(TestCaseError::fail("grant_credits failed"));
                }
            }
            SubEvent::Heartbeat { .. } | SubEvent::Resumed { .. } | SubEvent::Terminated { .. } => {
                return Ok(());
            }
        }
    }
    Ok(())
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    #[test]
    fn decode_row_triple_roundtrips_and_rejects_short_payloads(
        graph_byte in any::<u8>(),
        subject in prop::collection::vec(any::<u8>(), 0..=16),
        predicate in prop::collection::vec(any::<u8>(), 0..=16),
        object in prop::collection::vec(any::<u8>(), 0..=16),
        bad_len in 0usize..=16,
    ) {
        let terms: TripleTerms = ([graph_byte; 32], subject, predicate, object);
        let Ok(encoded) = postcard::to_allocvec(&terms) else {
            return Err(TestCaseError::fail("postcard encode failed"));
        };
        let row = Row {
            key: encoded.clone(),
            value: encoded,
            support: Vec::new(),
        };
        let Ok(decoded) = decode_row_triple(&row) else {
            return Err(TestCaseError::fail("valid row must decode"));
        };
        prop_assert_eq!(decoded, terms);

        // Fewer than 32 bytes cannot hold a [u8; 32] graph id.
        let corrupt = Row {
            key: vec![0xFFu8; bad_len],
            value: Vec::new(),
            support: Vec::new(),
        };
        prop_assert!(matches!(
            decode_row_triple(&corrupt),
            Err(BridgeError::CorruptRow)
        ));
    }

    #[test]
    fn unauthorized_graph_respects_disclosure_profile(
        graph_byte in any::<u8>(),
        vis_byte in any::<u8>(),
    ) {
        let Ok(dir) = tempdir() else {
            return Err(TestCaseError::fail("tempdir failed"));
        };
        let db_path = dir.path().join("idx.redb");
        let Ok(index) = GraphIndex::open(&db_path) else {
            return Err(TestCaseError::fail("GraphIndex::open failed"));
        };
        let graph = [graph_byte; 32];
        if index
            .rebuild(vec![make_triple(1, 0, graph, b"s", b"p", b"o")])
            .is_err()
        {
            return Err(TestCaseError::fail("rebuild failed"));
        }

        let query = GraphQueryIR::new(Pattern {
            graph,
            subject: None,
            predicate: None,
            object: None,
        });
        let mut bridge = GraphLiveSubBridge::new(HostConfig {
            store_epoch: 1,
            retention: 8,
            ring_cap: 4,
        });

        let disclose = StaticPolicy {
            readable: false,
            generation: 1,
            disclosure: DisclosureProfile::DiscloseUnauthorized,
        };
        let res = bridge.subscribe_pattern(&index, &disclose, [vis_byte; 32], &query, 8, None, 8);
        prop_assert!(matches!(res, Err(BridgeError::UnauthorizedGraph)));

        let hide = StaticPolicy {
            readable: false,
            generation: 1,
            disclosure: DisclosureProfile::LowDisclosure,
        };
        let Ok(sub_id) =
            bridge.subscribe_pattern(&index, &hide, [vis_byte; 32], &query, 8, None, 8)
        else {
            return Err(TestCaseError::fail("LowDisclosure must succeed"));
        };
        let mut view = BTreeSet::new();
        drain_view(&mut bridge, sub_id, &mut view)?;
        prop_assert!(view.is_empty());
    }

    #[test]
    fn vis_key_pattern_mismatch_rejected(
        graph_a in any::<u8>(),
        delta in 1u8..=200,
        vis_byte in any::<u8>(),
    ) {
        let Ok(dir) = tempdir() else {
            return Err(TestCaseError::fail("tempdir failed"));
        };
        let Ok(index) = GraphIndex::open(&dir.path().join("idx.redb")) else {
            return Err(TestCaseError::fail("GraphIndex::open failed"));
        };
        // A fresh index has no tables until rebuild runs (GraphIndex::open
        // docs); subscribe_pattern reads full index state, so initialize
        // the empty index first (this file's other tests rebuild with
        // triples; this one needs no content).
        if index.rebuild(std::iter::empty()).is_err() {
            return Err(TestCaseError::fail("rebuild failed"));
        }
        let policy = StaticPolicy {
            readable: true,
            generation: 1,
            disclosure: DisclosureProfile::DiscloseUnauthorized,
        };
        let mut bridge = GraphLiveSubBridge::new(HostConfig {
            store_epoch: 1,
            retention: 8,
            ring_cap: 4,
        });
        let vis_key = [vis_byte; 32];
        let q1 = GraphQueryIR::new(Pattern {
            graph: [graph_a; 32],
            subject: None,
            predicate: Some(b"p1".to_vec()),
            object: None,
        });
        let q2 = GraphQueryIR::new(Pattern {
            graph: [graph_a.wrapping_add(delta); 32],
            subject: None,
            predicate: Some(b"p1".to_vec()),
            object: None,
        });
        prop_assert!(
            bridge
                .subscribe_pattern(&index, &policy, vis_key, &q1, 8, None, 8)
                .is_ok()
        );
        prop_assert!(matches!(
            bridge.subscribe_pattern(&index, &policy, vis_key, &q2, 8, None, 8),
            Err(BridgeError::VisKeyPatternMismatch)
        ));
    }

    #[test]
    fn pattern_filtering_and_multi_support_withdrawal_refcounting(
        graph_byte in any::<u8>(),
        vis_byte in any::<u8>(),
        subj_bytes in prop::collection::vec(b'a'..=b'z', 1..=8),
        obj_bytes in prop::collection::vec(b'0'..=b'9', 1..=8),
    ) {
        let Ok(dir) = tempdir() else {
            return Err(TestCaseError::fail("tempdir failed"));
        };
        let Ok(index) = GraphIndex::open(&dir.path().join("idx.redb")) else {
            return Err(TestCaseError::fail("GraphIndex::open failed"));
        };
        let g = [graph_byte; 32];
        let t1 = make_triple(1, 0, g, &subj_bytes, b"role", &obj_bytes);
        let t2 = make_triple(2, 0, g, &subj_bytes, b"role", &obj_bytes);
        let noise = make_triple(3, 0, g, &subj_bytes, b"other", &obj_bytes);
        if index.rebuild(vec![t1.clone(), t2.clone(), noise.clone()]).is_err() {
            return Err(TestCaseError::fail("rebuild failed"));
        }

        let query = GraphQueryIR::new(Pattern {
            graph: g,
            subject: None,
            predicate: Some(b"role".to_vec()),
            object: None,
        });
        let policy = StaticPolicy {
            readable: true,
            generation: 1,
            disclosure: DisclosureProfile::DiscloseUnauthorized,
        };
        let mut bridge = GraphLiveSubBridge::new(HostConfig {
            store_epoch: 1,
            retention: 8,
            ring_cap: 8,
        });
        let vis = [vis_byte; 32];
        let Ok(sub_id) = bridge.subscribe_pattern(&index, &policy, vis, &query, 16, None, 8) else {
            return Err(TestCaseError::fail("subscribe_pattern failed"));
        };
        let mut view = BTreeSet::new();
        drain_view(&mut bridge, sub_id, &mut view)?;
        let expected_terms: TripleTerms = (g, subj_bytes.clone(), b"role".to_vec(), obj_bytes.clone());
        prop_assert_eq!(view.len(), 1);
        prop_assert!(view.contains(&expected_terms));

        // Out-of-pattern mutation does not advance watermark.
        let head_before = bridge.head(&vis);
        let Ok(noise_res) = bridge.apply_mutations(vis, &[noise], &[]) else {
            return Err(TestCaseError::fail("apply_mutations noise failed"));
        };
        prop_assert!(noise_res.is_none());
        prop_assert_eq!(bridge.head(&vis), head_before);

        // Withdrawing first support keeps triple alive.
        let _ = bridge.apply_mutations(vis, &[], &[t1]);
        drain_view(&mut bridge, sub_id, &mut view)?;
        prop_assert!(view.contains(&expected_terms));

        // Withdrawing second support retracts the triple.
        let _ = bridge.apply_mutations(vis, &[], &[t2]);
        drain_view(&mut bridge, sub_id, &mut view)?;
        prop_assert!(!view.contains(&expected_terms));
    }

    #[test]
    fn policy_epoch_bump_and_end_release_lifecycle(
        graph_byte in any::<u8>(),
        vis_byte in any::<u8>(),
    ) {
        let Ok(dir) = tempdir() else {
            return Err(TestCaseError::fail("tempdir failed"));
        };
        let Ok(index) = GraphIndex::open(&dir.path().join("idx.redb")) else {
            return Err(TestCaseError::fail("GraphIndex::open failed"));
        };
        let g = [graph_byte; 32];
        let t = make_triple(1, 0, g, b"alice", b"knows", b"bob");
        if index.rebuild(vec![t]).is_err() {
            return Err(TestCaseError::fail("rebuild failed"));
        }
        let query = GraphQueryIR::new(Pattern {
            graph: g,
            subject: None,
            predicate: None,
            object: None,
        });
        let policy = StaticPolicy {
            readable: true,
            generation: 1,
            disclosure: DisclosureProfile::DiscloseUnauthorized,
        };
        let mut bridge = GraphLiveSubBridge::new(HostConfig {
            store_epoch: 1,
            retention: 8,
            ring_cap: 8,
        });
        let vis = [vis_byte; 32];
        let Ok(sub_id) = bridge.subscribe_pattern(&index, &policy, vis, &query, 16, None, 8) else {
            return Err(TestCaseError::fail("subscribe_pattern failed"));
        };
        let mut view = BTreeSet::new();
        drain_view(&mut bridge, sub_id, &mut view)?;
        prop_assert_eq!(view.len(), 1);

        // Bumping policy epoch forces GapReset -> resnapshot recovering the same row.
        bridge.bump_policy_epoch(&vis);
        drain_view(&mut bridge, sub_id, &mut view)?;
        prop_assert_eq!(view.len(), 1);

        // End + release frees the subscription once.
        prop_assert!(bridge.end(sub_id, EndReason::Cancelled).is_ok());
        prop_assert!(bridge.release(sub_id));
        prop_assert!(!bridge.release(sub_id));
    }
}
