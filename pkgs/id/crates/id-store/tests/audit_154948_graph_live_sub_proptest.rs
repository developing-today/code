//! Property-based audit suite for `id_store::graph_live_sub` (run 154948).
//!
//! Covers complementary `GraphLiveSubBridge` invariants beyond the inline oracle:
//! multi-support reference counting on shared triples, non-matching mutation no-op
//! preservation of `head(&vis_key)`, `VisKeyPatternMismatch` and `UnauthorizedGraph`
//! fail-closed errors, and `bump_policy_epoch` -> `GapReset` -> `resnapshot` -> `end`/`release`.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeSet;

use id_core::graph::live_sub::{DeltaOp, EndReason, GapReason, HostConfig, SubEvent};
use id_core::graph::query::{DisclosureProfile, GraphReadPolicy};
use id_core::signed_envelope::LogicalGraphId;
use id_store::graph_index::{AssertionKey, GraphIndex, IndexedTriple, Pattern};
use id_store::graph_live_sub::{BridgeError, GraphLiveSubBridge, TripleTerms, decode_row_triple};
use id_store::graph_query_ir::GraphQueryIR;
use proptest::prelude::*;
use tempfile::tempdir;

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
) {
    // Current contract: `reset` is a snapshot-level flag carried on EVERY
    // page of the snapshot (id-core live_sub `poll`), so the view is
    // cleared once when a reset snapshot starts, not per page.
    let mut in_snapshot = false;
    loop {
        match bridge.poll(sub_id).unwrap() {
            SubEvent::SnapshotPage {
                rows,
                complete,
                reset,
                ..
            } => {
                if reset && !in_snapshot {
                    state.clear();
                }
                in_snapshot = !complete;
                for row in rows {
                    state.insert(decode_row_triple(&row).unwrap());
                }
                if complete {
                    break;
                }
            }
            SubEvent::Delta { batch, .. } => {
                for op in &batch.ops {
                    match op {
                        DeltaOp::Insert { key, .. } => {
                            let terms: TripleTerms = postcard::from_bytes(key).unwrap();
                            state.insert(terms);
                        }
                        DeltaOp::Retract { key, .. } => {
                            let terms: TripleTerms = postcard::from_bytes(key).unwrap();
                            state.remove(&terms);
                        }
                        DeltaOp::Update { .. } => {}
                    }
                }
            }
            SubEvent::GapReset { .. } => {
                state.clear();
                bridge.resnapshot(sub_id).unwrap();
            }
            SubEvent::Stalled { .. } => {
                bridge.grant_credits(sub_id, 8).unwrap();
            }
            SubEvent::Heartbeat { .. }
            | SubEvent::Resumed { .. }
            | SubEvent::Terminated { .. } => break,
        }
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    /// A triple backed by `support_count` distinct assertion keys remains visible
    /// until the final support is withdrawn, and non-matching mutations are no-ops.
    #[test]
    fn multi_support_refcount_and_non_matching_mutation_noop(
        support_count in 1u8..7,
        subject_byte in b'a'..=b'z',
        object_byte in b'0'..=b'9',
        noise_count in 0u8..5,
    ) {
        let dir = tempdir().unwrap();
        let index = GraphIndex::open(&dir.path().join("idx.redb")).unwrap();
        // Current contract: a fresh index has no tables until rebuild runs.
        index.rebuild([]).unwrap();
        let g_target = [11u8; 32];
        let g_other = [22u8; 32];

        let query = GraphQueryIR::new(Pattern {
            graph: g_target,
            subject: None,
            predicate: Some(b"member".to_vec()),
            object: None,
        });
        let policy = StaticPolicy {
            readable: true,
            disclosure: DisclosureProfile::DiscloseUnauthorized,
        };
        let mut bridge = GraphLiveSubBridge::new(HostConfig {
            store_epoch: 1,
            retention: 16,
            ring_cap: 8,
        });
        let vis = [1u8; 32];
        let sub_id = bridge
            .subscribe_pattern(&index, &policy, vis, &query, 16, None, 8)
            .unwrap();

        let mut view = BTreeSet::new();
        drain_view(&mut bridge, sub_id, &mut view);
        prop_assert!(view.is_empty());

        let supports: Vec<IndexedTriple> = (1..=support_count)
            .map(|r| make_triple(r, 0, g_target, &[subject_byte], b"member", &[object_byte]))
            .collect();
        let wm_after_assert = bridge.apply_mutations(vis, &supports, &[]).unwrap();
        prop_assert!(wm_after_assert.is_some());
        drain_view(&mut bridge, sub_id, &mut view);
        let expected_term: TripleTerms = (
            g_target,
            vec![subject_byte],
            b"member".to_vec(),
            vec![object_byte],
        );
        prop_assert_eq!(view.len(), 1);
        prop_assert!(view.contains(&expected_term));

        // Non-matching mutations (wrong graph or wrong predicate) must return Ok(None)
        // and leave the causal watermark unchanged.
        let head_before_noise = bridge.head(&vis);
        let noise: Vec<IndexedTriple> = (0..noise_count)
            .map(|i| {
                if i % 2 == 0 {
                    make_triple(100 + i, 0, g_other, &[subject_byte], b"member", &[object_byte])
                } else {
                    make_triple(100 + i, 0, g_target, &[subject_byte], b"other", &[object_byte])
                }
            })
            .collect();
        let noise_wm = bridge.apply_mutations(vis, &noise, &noise).unwrap();
        prop_assert!(noise_wm.is_none());
        prop_assert_eq!(bridge.head(&vis), head_before_noise);

        // Withdrawing all but the final support keeps the triple visible.
        for support in &supports[..supports.len() - 1] {
            bridge.apply_mutations(vis, &[], std::slice::from_ref(support)).unwrap();
            drain_view(&mut bridge, sub_id, &mut view);
            prop_assert!(view.contains(&expected_term));
        }

        // Withdrawing the final support retracts the triple.
        if let Some(last) = supports.last() {
            bridge.apply_mutations(vis, &[], std::slice::from_ref(last)).unwrap();
            drain_view(&mut bridge, sub_id, &mut view);
            prop_assert!(view.is_empty());
        }
    }

    /// Reusing a `VisKey` with a conflicting pattern fails with `VisKeyPatternMismatch`,
    /// and unauthorized graphs fail closed under `DiscloseUnauthorized`.
    #[test]
    fn vis_key_pattern_mismatch_and_unauthorized_fail_closed(
        s1 in b'a'..=b'm',
        s2 in b'n'..=b'z',
        vis_byte in 1u8..250,
    ) {
        let dir = tempdir().unwrap();
        let index = GraphIndex::open(&dir.path().join("idx_err.redb")).unwrap();
        // Current contract: a fresh index has no tables until rebuild runs.
        index.rebuild([]).unwrap();
        let g = [33u8; 32];

        let q1 = GraphQueryIR::new(Pattern {
            graph: g,
            subject: Some(vec![s1]),
            predicate: None,
            object: None,
        });
        let q2 = GraphQueryIR::new(Pattern {
            graph: g,
            subject: Some(vec![s2]),
            predicate: None,
            object: None,
        });
        let allow = StaticPolicy {
            readable: true,
            disclosure: DisclosureProfile::DiscloseUnauthorized,
        };
        let deny = StaticPolicy {
            readable: false,
            disclosure: DisclosureProfile::DiscloseUnauthorized,
        };
        let mut bridge = GraphLiveSubBridge::new(HostConfig {
            store_epoch: 1,
            retention: 8,
            ring_cap: 4,
        });
        let vis = [vis_byte; 32];

        let _sub = bridge
            .subscribe_pattern(&index, &allow, vis, &q1, 4, None, 4)
            .unwrap();
        let mismatch = bridge.subscribe_pattern(&index, &allow, vis, &q2, 4, None, 4);
        prop_assert!(matches!(mismatch, Err(BridgeError::VisKeyPatternMismatch)));

        let unauth_vis = [vis_byte.wrapping_add(1); 32];
        let unauth = bridge.subscribe_pattern(&index, &deny, unauth_vis, &q1, 4, None, 4);
        prop_assert!(matches!(unauth, Err(BridgeError::UnauthorizedGraph)));
    }

    /// Bumping policy epoch forces `GapReset(PolicyEpoch)`, `resnapshot` restores exact
    /// materialized rows, and `end` + `release` frees the subscription once.
    #[test]
    fn policy_epoch_bump_resnapshot_and_release_lifecycle(
        rows in prop::collection::vec((b'a'..=b'f', b'0'..=b'5'), 1..10),
    ) {
        let dir = tempdir().unwrap();
        let index = GraphIndex::open(&dir.path().join("idx_epoch.redb")).unwrap();
        // Current contract: a fresh index has no tables until rebuild runs.
        index.rebuild([]).unwrap();
        let g = [44u8; 32];
        let initial: Vec<IndexedTriple> = rows
            .iter()
            .enumerate()
            .map(|(i, &(s, o))| make_triple((i as u8).saturating_add(1), 0, g, &[s], b"p", &[o]))
            .collect();
        index.rebuild(initial).unwrap();

        let expected: BTreeSet<TripleTerms> = rows
            .into_iter()
            .map(|(s, o)| (g, vec![s], b"p".to_vec(), vec![o]))
            .collect();

        let query = GraphQueryIR::new(Pattern {
            graph: g,
            subject: None,
            predicate: Some(b"p".to_vec()),
            object: None,
        });
        let policy = StaticPolicy {
            readable: true,
            disclosure: DisclosureProfile::DiscloseUnauthorized,
        };
        let mut bridge = GraphLiveSubBridge::new(HostConfig {
            store_epoch: 1,
            retention: 8,
            ring_cap: 4,
        });
        let vis = [77u8; 32];
        let sub_id = bridge
            .subscribe_pattern(&index, &policy, vis, &query, 16, None, 4)
            .unwrap();

        let mut view = BTreeSet::new();
        drain_view(&mut bridge, sub_id, &mut view);
        prop_assert_eq!(&view, &expected);

        bridge.bump_policy_epoch(&vis);
        let gap_event = bridge.poll(sub_id).unwrap();
        prop_assert!(
            matches!(
                gap_event,
                SubEvent::GapReset {
                    reason: GapReason::PolicyEpoch
                }
            ),
            "expected GapReset with PolicyEpoch"
        );

        view.clear();
        bridge.resnapshot(sub_id).unwrap();
        drain_view(&mut bridge, sub_id, &mut view);
        prop_assert_eq!(view, expected);

        bridge.end(sub_id, EndReason::Cancelled).unwrap();
        prop_assert!(bridge.release(sub_id));
        prop_assert!(!bridge.release(sub_id));
    }
}
