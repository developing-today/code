//! Property-based audit tests for `id_store::graph_live_feed` (#4405, #20785).
//!
//! Validates:
//! 1. Session handle monotonicity, idempotent close, and fail-closed unknown-session errors.
//! 2. Malformed wire payloads, zero `page_rows`, unauthorized `cap_proof`, and zero
//!    `auth.max_rows` refusal boundaries.
//! 3. Incremental `on_index_commit` insert/retraction convergence with strict graph
//!    read-policy isolation (never leaking unreadable graphs).
//! 4. `IndexMaskedMatrix::build` + `ensure_fresh` staleness detection on policy epoch
//!    bumps and visible frontier advances, paired with `refresh_policies` `GapReset`.
//! 5. `revoke_sub` and `revoke_vis_key` termination, idempotency, and feed cleanup.
//! 6. Stable `LiveFeedError::class()`, `Display`, and `Debug` implementations.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeSet;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use proptest::prelude::*;
use tempfile::TempDir;

use id_core::graph::accelerator::VisibilityScope;
use id_core::graph::live_query::{QueryFeed, SubQuerySpec};
use id_core::graph::live_sub::{EndReason, GapReason, HostConfig, SubError};
use id_core::graph::live_sub_wire::{ClientFrame, HostFrame, Refusal, SubRegister};
use id_core::graph::query::{
    DisclosureProfile, GraphReadPolicy, Profile, Query, TermPattern, TriplePattern, Variable,
};
use id_core::graph::term::Term;
use id_core::signed_envelope::LogicalGraphId;

use id_store::graph_index::{
    AssertionKey, GraphIndex, IndexBatch, IndexDurability, IndexedTriple, RetractionEntry,
};
use id_store::graph_live_feed::{
    AuthorizedSubscription, GraphIndexLiveAdapter, IndexMaskedMatrix, LiveFeedError,
    LiveSubAuthorizer,
};

const PREDICATES: [&str; 3] = ["likes", "owns", "links"];

fn encode_term(label: &str) -> Vec<u8> {
    Term::typed(1, label.as_bytes().to_vec())
        .to_bytes()
        .unwrap()
}

fn make_triple(rec_id: u32, graph: [u8; 32], subj: &str, pred: &str, obj: &str) -> IndexedTriple {
    let mut record = [0u8; 32];
    record[..4].copy_from_slice(&rec_id.to_be_bytes());
    IndexedTriple {
        key: AssertionKey { record, index: 0 },
        graph,
        subject: encode_term(subj),
        predicate: encode_term(pred),
        object: encode_term(obj),
    }
}

fn open_temp_index() -> (TempDir, GraphIndex) {
    let dir = TempDir::new().unwrap();
    let path = dir.path().join("graph_live_feed_audit.redb");
    let index = GraphIndex::open(&path).unwrap();
    index.rebuild([]).unwrap();
    (dir, index)
}

fn host_config() -> HostConfig {
    HostConfig {
        store_epoch: 1,
        retention: 64,
        ring_cap: 32,
    }
}

#[derive(Clone)]
struct DynamicPolicy {
    readable: BTreeSet<[u8; 32]>,
    generation: Arc<AtomicU64>,
    disclosure: DisclosureProfile,
}

impl DynamicPolicy {
    fn new(readable: BTreeSet<[u8; 32]>, generation: Arc<AtomicU64>) -> Self {
        Self {
            readable,
            generation,
            disclosure: DisclosureProfile::LowDisclosure,
        }
    }
}

impl GraphReadPolicy for DynamicPolicy {
    fn may_read(&self, graph: &LogicalGraphId) -> bool {
        self.readable.contains(graph.as_bytes())
    }

    fn authority_generation(&self) -> u64 {
        self.generation.load(Ordering::Relaxed)
    }

    fn disclosure_profile(&self) -> DisclosureProfile {
        self.disclosure
    }
}

struct TestAuthorizer {
    scope: [u8; 32],
    readable: BTreeSet<[u8; 32]>,
    generation: Arc<AtomicU64>,
    max_rows: usize,
}

impl LiveSubAuthorizer for TestAuthorizer {
    fn authorize(&self, _spec: &SubQuerySpec, cap_proof: &[u8]) -> Option<AuthorizedSubscription> {
        (cap_proof == b"ok").then(|| AuthorizedSubscription {
            scope: self.scope,
            policy: Box::new(DynamicPolicy::new(
                self.readable.clone(),
                Arc::clone(&self.generation),
            )),
            profile: Profile::INITIAL,
            max_rows: self.max_rows,
        })
    }
}

fn predicate_query(graph: [u8; 32], pred: &str) -> Query {
    let s = Variable::new("s").unwrap();
    let o = Variable::new("o").unwrap();
    Query {
        patterns: vec![TriplePattern {
            graph: Some(LogicalGraphId::new(graph)),
            subject: Some(TermPattern::Var(s.clone())),
            predicate: Some(TermPattern::Exact(Term::typed(1, pred.as_bytes().to_vec()))),
            object: Some(TermPattern::Var(o.clone())),
        }],
        projection: vec![s, o],
        limit: None,
        cursor: None,
    }
}

fn valid_register_frame(
    graph: [u8; 32],
    pred: &str,
    cap_proof: &[u8],
    page_rows: u32,
) -> ClientFrame {
    let qir = SubQuerySpec::new(predicate_query(graph, pred))
        .encode()
        .unwrap();
    ClientFrame::Register(SubRegister {
        query_ir: qir,
        cap_proof: cap_proof.to_vec(),
        resume: None,
        initial_credits: 16,
        page_rows,
    })
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    #[test]
    fn prop_session_lifecycle_and_unknown_session_fail_closed(
        open_count in 1usize..12,
        extra_unknown_id in 100u64..10_000,
    ) {
        let (_dir, index) = open_temp_index();
        let mut adapter = GraphIndexLiveAdapter::new(host_config());
        let g = [1u8; 32];
        let auth = TestAuthorizer {
            scope: [0x11u8; 32],
            readable: BTreeSet::from([g]),
            generation: Arc::new(AtomicU64::new(1)),
            max_rows: 128,
        };

        let mut handles = Vec::with_capacity(open_count);
        for expected in 1..=open_count {
            let sid = adapter.open_session();
            prop_assert_eq!(sid, u64::try_from(expected).unwrap());
            handles.push(sid);
        }

        // Unknown session fails closed on both bytes and frame entrypoints.
        let unknown_bytes_err = adapter
            .handle_client_bytes(extra_unknown_id, &index, &auth, &[])
            .unwrap_err();
        prop_assert!(matches!(unknown_bytes_err, LiveFeedError::UnknownSession(id) if id == extra_unknown_id));
        prop_assert_eq!(unknown_bytes_err.class(), "unknown_session");

        let unknown_frame_err = adapter
            .handle_client_frame(
                extra_unknown_id,
                &index,
                &auth,
                valid_register_frame(g, "likes", b"ok", 8),
            )
            .unwrap_err();
        prop_assert!(matches!(unknown_frame_err, LiveFeedError::UnknownSession(id) if id == extra_unknown_id));

        // Closing each opened session is idempotent and immediately invalidates the handle.
        for sid in handles {
            prop_assert!(adapter.close_session(sid));
            prop_assert!(!adapter.close_session(sid));
            let err = adapter
                .handle_client_bytes(sid, &index, &auth, &[])
                .unwrap_err();
            prop_assert!(matches!(err, LiveFeedError::UnknownSession(id) if id == sid));
        }
    }

    #[test]
    fn prop_malformed_wire_and_boundary_refusals(
        junk in proptest::collection::vec(any::<u8>(), 1..64),
        bad_proof in proptest::collection::vec(any::<u8>(), 0..16).prop_filter("not ok", |b| b.as_slice() != b"ok"),
    ) {
        let (_dir, index) = open_temp_index();
        let mut adapter = GraphIndexLiveAdapter::new(host_config());
        let sid = adapter.open_session();
        let g = [2u8; 32];
        let auth = TestAuthorizer {
            scope: [0x22u8; 32],
            readable: BTreeSet::from([g]),
            generation: Arc::new(AtomicU64::new(1)),
            max_rows: 64,
        };

        // Undecodable wire bytes refuse with Malformed if ClientFrame::decode fails.
        if ClientFrame::decode(&junk).is_err() {
            let frames = adapter
                .handle_client_bytes(sid, &index, &auth, &junk)
                .unwrap();
            prop_assert!(matches!(
                frames.as_slice(),
                [HostFrame::Refused { sub_id: None, refusal: Refusal::Malformed }]
            ), "expected the asserted condition to hold");
        }

        // Invalid query_ir refuses with Malformed.
        if SubQuerySpec::decode(&junk).is_err() {
            let frames = adapter
                .handle_client_frame(
                    sid,
                    &index,
                    &auth,
                    ClientFrame::Register(SubRegister {
                        query_ir: junk.clone(),
                        cap_proof: b"ok".to_vec(),
                        resume: None,
                        initial_credits: 4,
                        page_rows: 8,
                    }),
                )
                .unwrap();
            prop_assert!(matches!(
                frames.as_slice(),
                [HostFrame::Refused { sub_id: None, refusal: Refusal::Malformed }]
            ), "expected the asserted condition to hold");
        }

        // Unauthorized cap_proof refuses with Unavailable.
        let unauth_frames = adapter
            .handle_client_frame(sid, &index, &auth, valid_register_frame(g, "likes", &bad_proof, 8))
            .unwrap();
        prop_assert!(matches!(
            unauth_frames.as_slice(),
            [HostFrame::Refused { sub_id: None, refusal: Refusal::Unavailable }]
        ), "expected the asserted condition to hold");

        // Zero page_rows refuses with Malformed.
        let zero_page_frames = adapter
            .handle_client_frame(sid, &index, &auth, valid_register_frame(g, "likes", b"ok", 0))
            .unwrap();
        prop_assert!(matches!(
            zero_page_frames.as_slice(),
            [HostFrame::Refused { sub_id: None, refusal: Refusal::Malformed }]
        ), "expected the asserted condition to hold");

        // Zero auth.max_rows refuses with Unavailable.
        let zero_max_auth = TestAuthorizer {
            scope: [0x22u8; 32],
            readable: BTreeSet::from([g]),
            generation: Arc::new(AtomicU64::new(1)),
            max_rows: 0,
        };
        let zero_max_frames = adapter
            .handle_client_frame(
                sid,
                &index,
                &zero_max_auth,
                valid_register_frame(g, "likes", b"ok", 8),
            )
            .unwrap();
        prop_assert!(matches!(
            zero_max_frames.as_slice(),
            [HostFrame::Refused { sub_id: None, refusal: Refusal::Unavailable }]
        ), "expected the asserted condition to hold");
        prop_assert_eq!(adapter.driver().feed_count(), 0);
    }

    #[test]
    fn prop_incremental_commit_and_retraction_convergence(
        initial_pairs in proptest::collection::vec((0u8..8, 0u8..8, any::<bool>()), 1..10),
        delta_pairs in proptest::collection::vec((0u8..8, 0u8..8, any::<bool>()), 1..8),
        retract_first in any::<bool>(),
    ) {
        let (_dir, index) = open_temp_index();
        let g_read = [3u8; 32];
        let g_hidden = [4u8; 32];
        let mut next_rec = 1u32;

        let mut initial_triples = Vec::new();
        let mut expected_readable_rows: BTreeSet<(u8, u8)> = BTreeSet::new();
        for &(s, o, is_readable) in &initial_pairs {
            let graph = if is_readable { g_read } else { g_hidden };
            initial_triples.push(make_triple(
                next_rec,
                graph,
                &format!("s{s}"),
                PREDICATES[0],
                &format!("o{o}"),
            ));
            next_rec += 1;
            if is_readable {
                expected_readable_rows.insert((s, o));
            }
        }
        let _ = index
            .commit_batch(
                IndexBatch {
                    triples: initial_triples.clone(),
                    ..IndexBatch::default()
                },
                IndexDurability::Immediate,
            )
            .unwrap();

        let mut adapter = GraphIndexLiveAdapter::new(host_config());
        let sid = adapter.open_session();
        let auth = TestAuthorizer {
            scope: [0x33u8; 32],
            readable: BTreeSet::from([g_read]),
            generation: Arc::new(AtomicU64::new(1)),
            max_rows: 256,
        };

        let reg_frames = adapter
            .handle_client_frame(
                sid,
                &index,
                &auth,
                valid_register_frame(g_read, PREDICATES[0], b"ok", 16),
            )
            .unwrap();
        let mut seeded_row_count = 0usize;
        let mut got_registered = false;
        for frame in &reg_frames {
            match frame {
                HostFrame::Registered { .. } => got_registered = true,
                HostFrame::SnapshotPage { rows, .. } => seeded_row_count += rows.len(),
                _ => {}
            }
        }
        prop_assert!(got_registered);
        prop_assert_eq!(seeded_row_count, expected_readable_rows.len());

        // Commit incremental additions across both readable and unreadable graphs.
        let mut delta_triples = Vec::new();
        let mut new_readable = false;
        for &(s, o, is_readable) in &delta_pairs {
            let graph = if is_readable { g_read } else { g_hidden };
            delta_triples.push(make_triple(
                next_rec,
                graph,
                &format!("s{s}"),
                PREDICATES[0],
                &format!("o{o}"),
            ));
            next_rec += 1;
            if is_readable && expected_readable_rows.insert((s, o)) {
                new_readable = true;
            }
        }
        let add_commit = index
            .commit_batch(
                IndexBatch {
                    triples: delta_triples,
                    ..IndexBatch::default()
                },
                IndexDurability::Immediate,
            )
            .unwrap();
        let dispatch = adapter.on_index_commit(&index, &add_commit).unwrap();
        prop_assert_eq!(dispatch.outcomes.len(), 1);
        if new_readable {
            prop_assert!(!dispatch.frames.is_empty());
        }

        // Optional retraction of an initial triple must succeed cleanly without errors.
        if retract_first {
            if let Some(first) = initial_triples.first() {
                let ret_commit = index
                    .commit_batch(
                        IndexBatch {
                            retractions: vec![RetractionEntry::assertion(
                                first.graph,
                                first.key,
                                [0xEEu8; 32],
                            )],
                            ..IndexBatch::default()
                        },
                        IndexDurability::Immediate,
                    )
                    .unwrap();
                let ret_dispatch = adapter.on_index_commit(&index, &ret_commit).unwrap();
                prop_assert_eq!(ret_dispatch.outcomes.len(), 1);
                prop_assert!(ret_dispatch.outcomes[0].is_ok());
            }
        }
    }

    #[test]
    fn prop_policy_epoch_refresh_and_masked_matrix_freshness(
        initial_gen in 1u64..100,
        bump in 1u64..10,
        row_count in 1usize..8,
    ) {
        let (_dir, index) = open_temp_index();
        let g_read = [5u8; 32];
        let triples: Vec<_> = (0..row_count)
            .map(|i| {
                make_triple(
                    u32::try_from(i + 1).unwrap(),
                    g_read,
                    &format!("s{i}"),
                    PREDICATES[1],
                    &format!("o{i}"),
                )
            })
            .collect();
        let _ = index
            .commit_batch(
                IndexBatch {
                    triples,
                    ..IndexBatch::default()
                },
                IndexDurability::Immediate,
            )
            .unwrap();

        let generation = Arc::new(AtomicU64::new(initial_gen));
        let policy = DynamicPolicy::new(BTreeSet::from([g_read]), Arc::clone(&generation));
        let scope = VisibilityScope::new([LogicalGraphId::new(g_read)]);

        let matrix = IndexMaskedMatrix::build(&index, &policy, &scope).unwrap();
        prop_assert!(matrix.ensure_fresh(&index, &policy).is_ok());
        prop_assert_eq!(matrix.matrix().policy_epoch(), initial_gen);

        let mut adapter = GraphIndexLiveAdapter::new(host_config());
        let sid = adapter.open_session();
        let auth = TestAuthorizer {
            scope: [0x55u8; 32],
            readable: BTreeSet::from([g_read]),
            generation: Arc::clone(&generation),
            max_rows: 128,
        };
        let _ = adapter
            .handle_client_frame(
                sid,
                &index,
                &auth,
                valid_register_frame(g_read, PREDICATES[1], b"ok", 16),
            )
            .unwrap();

        // Advancing policy authority generation invalidates IndexMaskedMatrix and emits GapReset.
        generation.store(initial_gen.saturating_add(bump), Ordering::Relaxed);
        let stale_err = matrix.ensure_fresh(&index, &policy).unwrap_err();
        prop_assert!(matches!(stale_err, LiveFeedError::StaleMask));
        prop_assert_eq!(stale_err.class(), "stale_mask");

        let refreshed = adapter.refresh_policies(&index).unwrap();
        let saw_policy_gap = refreshed.frames.iter().any(|(s, fs)| {
            *s == sid
                && fs.iter().any(|f| {
                    matches!(
                        f,
                        HostFrame::GapReset {
                            reason: GapReason::PolicyEpoch,
                            ..
                        }
                    )
                })
        });
        prop_assert!(saw_policy_gap);

        // Rebuild matrix at new generation, then advance visible frontier via a new commit.
        let fresh_matrix = IndexMaskedMatrix::build(&index, &policy, &scope).unwrap();
        prop_assert!(fresh_matrix.ensure_fresh(&index, &policy).is_ok());

        let _ = index
            .commit_batch(
                IndexBatch {
                    triples: vec![make_triple(
                        u32::try_from(row_count + 100).unwrap(),
                        g_read,
                        "s_extra",
                        PREDICATES[1],
                        "o_extra",
                    )],
                    ..IndexBatch::default()
                },
                IndexDurability::Immediate,
            )
            .unwrap();
        let frontier_err = fresh_matrix.ensure_fresh(&index, &policy).unwrap_err();
        prop_assert!(matches!(frontier_err, LiveFeedError::StaleMask));
    }

    #[test]
    fn prop_revoke_sub_and_revoke_vis_key_cleanup(
        session_count in 2usize..5,
    ) {
        let (_dir, index) = open_temp_index();
        let g = [6u8; 32];
        let scope = [0x66u8; 32];
        let mut adapter = GraphIndexLiveAdapter::new(host_config());
        let auth = TestAuthorizer {
            scope,
            readable: BTreeSet::from([g]),
            generation: Arc::new(AtomicU64::new(1)),
            max_rows: 64,
        };

        let mut registered: Vec<(u64, u64)> = Vec::new();
        for _ in 0..session_count {
            let sid = adapter.open_session();
            let frames = adapter
                .handle_client_frame(
                    sid,
                    &index,
                    &auth,
                    valid_register_frame(g, PREDICATES[2], b"ok", 8),
                )
                .unwrap();
            let sub_id = frames
                .iter()
                .find_map(|f| match f {
                    HostFrame::Registered { sub_id } => Some(*sub_id),
                    _ => None,
                })
                .unwrap();
            registered.push((sid, sub_id));
        }
        prop_assert_eq!(adapter.driver().feed_count(), 1);

        // Revoke the first subscription individually and verify idempotency.
        let (first_sid, first_sub) = registered[0];
        let (rev_sid, rev_frames) = adapter.revoke_sub(first_sub).unwrap();
        prop_assert_eq!(rev_sid, first_sid);
        prop_assert!(rev_frames.iter().any(|f| matches!(
            f,
            HostFrame::Terminated {
                sub_id,
                reason: EndReason::Revoked
            } if *sub_id == first_sub
        )), "expected the asserted condition to hold");
        prop_assert!(adapter.revoke_sub(first_sub).is_none());

        // Revoke the shared VisKey to terminate all remaining subscriptions and unregister the feed.
        let vis_key = QueryFeed::new(&scope, predicate_query(g, PREDICATES[2]), 64).vis_key();
        let revoked_all = adapter.revoke_vis_key(&vis_key);
        let terminated_ids: BTreeSet<u64> = revoked_all
            .iter()
            .flat_map(|(_, fs)| fs.iter())
            .filter_map(|f| match f {
                HostFrame::Terminated {
                    sub_id,
                    reason: EndReason::Revoked,
                } => Some(*sub_id),
                _ => None,
            })
            .collect();
        for &(_, sub_id) in &registered[1..] {
            prop_assert!(terminated_ids.contains(&sub_id));
        }
        prop_assert_eq!(adapter.driver().feed_count(), 0);
        prop_assert!(adapter.revoke_vis_key(&vis_key).is_empty());
    }

    #[test]
    fn prop_error_class_and_display_stability(
        sid in any::<u64>(),
        sub_id in any::<u64>(),
        seq in any::<u64>(),
    ) {
        let cases = [
            (LiveFeedError::InvalidTermEncoding, "invalid_term_encoding"),
            (LiveFeedError::UnknownSession(sid), "unknown_session"),
            (LiveFeedError::StaleMask, "stale_mask"),
            (LiveFeedError::from(SubError::UnknownSub(sub_id)), "unknown_sub"),
            (LiveFeedError::from(SubError::CursorMismatch(seq)), "cursor_mismatch"),
            (
                LiveFeedError::from(SubError::CursorAhead {
                    cursor: seq.saturating_add(1),
                    head: seq,
                }),
                "cursor_ahead",
            ),
            (LiveFeedError::from(SubError::EmptyPage), "empty_page"),
        ];
        for (err, expected_class) in cases {
            prop_assert_eq!(err.class(), expected_class);
            prop_assert!(!err.to_string().is_empty());
        }

        let adapter = GraphIndexLiveAdapter::new(host_config());
        let dbg = format!("{adapter:?}");
        prop_assert!(dbg.contains("GraphIndexLiveAdapter"));
    }
}
