//! Cross-module property-based integration tests spanning `graph_live_feed`,
//! `graph_live_sub`, and `graph_query_ir` (#4405).
//!
//! Invariants verified:
//! 1. Paginated `GraphQueryIR::scan`, `GraphLiveSubBridge::subscribe_pattern`
//!    initial snapshot seeding, and `GraphIndexLiveAdapter::register_feed`
//!    agree on the exact visible triple set and never leak unreadable graphs.
//! 2. Across randomized `IndexBatch` assertions and retractions on readable and
//!    unreadable graphs, `GraphLiveSubBridge` and `GraphIndexLiveAdapter`
//!    converge to the exact ground-truth `GraphQueryIR::scan` projection.
//! 3. Advancing `authority_generation()` expires `GraphQueryIR` cursors with
//!    `QueryError::CursorExpired`, triggers `HostFrame::GapReset { PolicyEpoch }`
//!    in `GraphIndexLiveAdapter::refresh_policies`, and triggers
//!    `SubEvent::GapReset { PolicyEpoch }` in `GraphLiveSubBridge`.
//! 4. `DisclosureProfile::DiscloseUnauthorized` vs `LowDisclosure`, unauthorized
//!    `cap_proof`, and malformed wire payloads fail closed across all three
//!    modules.
//! 5. Binding two distinct patterns to the same `VisKey` fails closed with
//!    `BridgeError::VisKeyPatternMismatch`, and `GraphIndexLiveAdapter`
//!    session close/unknown-session lifecycles are idempotent and clean.
//! 6. `IndexMaskedMatrix::ensure_fresh` detects policy-epoch staleness with
//!    `LiveFeedError::StaleMask`, and `revoke_vis_key` emits
//!    `HostFrame::Terminated { EndReason::Revoked }`.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use proptest::prelude::*;
use tempfile::TempDir;

use id_core::graph::accelerator::VisibilityScope;
use id_core::graph::live_query::{QueryFeed, SubQuerySpec, row_key};
use id_core::graph::live_sub::{DeltaOp, EndReason, GapReason, HostConfig, SubEvent, VisKey};
use id_core::graph::live_sub_wire::{ClientFrame, HostFrame, Refusal, SubRegister};
use id_core::graph::query::{
    DisclosureProfile, GraphReadPolicy, Profile, Query, TermPattern, TriplePattern, Variable,
};
use id_core::graph::term::Term;
use id_core::signed_envelope::LogicalGraphId;

use id_store::graph_index::{
    AssertionKey, GraphIndex, IndexBatch, IndexDurability, IndexedTriple, Pattern, RetractionEntry,
};
use id_store::graph_live_feed::{
    AuthorizedSubscription, GraphIndexLiveAdapter, IndexMaskedMatrix, LiveFeedError,
    LiveSubAuthorizer,
};
use id_store::graph_live_sub::{BridgeError, GraphLiveSubBridge, TripleTerms, decode_row_triple};
use id_store::graph_query_ir::{GraphQueryIR, QueryError};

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

fn triple_terms(t: &IndexedTriple) -> TripleTerms {
    (
        t.graph,
        t.subject.clone(),
        t.predicate.clone(),
        t.object.clone(),
    )
}

#[derive(Clone)]
struct DynamicPolicy {
    readable: BTreeSet<[u8; 32]>,
    generation: Arc<AtomicU64>,
    disclosure: DisclosureProfile,
}

impl DynamicPolicy {
    fn new(readable: BTreeSet<[u8; 32]>, generation: u64, disclosure: DisclosureProfile) -> Self {
        Self {
            readable,
            generation: Arc::new(AtomicU64::new(generation)),
            disclosure,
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
            policy: Box::new(DynamicPolicy {
                readable: self.readable.clone(),
                generation: Arc::clone(&self.generation),
                disclosure: DisclosureProfile::LowDisclosure,
            }),
            profile: Profile::INITIAL,
            max_rows: self.max_rows,
        })
    }
}

fn core_predicate_query(graph: [u8; 32], pred: &str) -> Query {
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

fn pattern_for_predicate(graph: [u8; 32], pred: &str) -> Pattern {
    Pattern {
        graph,
        subject: None,
        predicate: Some(encode_term(pred)),
        object: None,
    }
}

fn scan_all_query_ir(
    index: &GraphIndex,
    policy: &dyn GraphReadPolicy,
    query: &GraphQueryIR,
    page_size: usize,
) -> Result<BTreeSet<TripleTerms>, QueryError> {
    let mut out = BTreeSet::new();
    let mut cursor: Option<Vec<u8>> = None;
    loop {
        let page = query.scan(index, policy, cursor.as_deref(), page_size)?;
        for triple in &page.rows {
            out.insert(triple_terms(triple));
        }
        match page.next_cursor {
            Some(next) => cursor = Some(next),
            None => break,
        }
    }
    Ok(out)
}

fn drain_bridge_view(
    bridge: &mut GraphLiveSubBridge,
    sub_id: u64,
    state: &mut BTreeSet<TripleTerms>,
) {
    loop {
        match bridge.poll(sub_id).unwrap() {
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
                bridge.grant_credits(sub_id, 16).unwrap();
            }
            SubEvent::Heartbeat { .. } | SubEvent::Resumed { .. } | SubEvent::Terminated { .. } => {
                break;
            }
        }
    }
}

#[derive(Debug, Clone)]
struct TripleSpec {
    in_g1: bool,
    subj: u8,
    pred_idx: usize,
    obj: u8,
}

fn arb_triple_spec() -> impl Strategy<Value = TripleSpec> {
    (any::<bool>(), 0u8..8, 0usize..3, 0u8..8).prop_map(|(in_g1, subj, pred_idx, obj)| TripleSpec {
        in_g1,
        subj,
        pred_idx,
        obj,
    })
}

fn open_temp_index() -> (TempDir, GraphIndex) {
    let dir = TempDir::new().unwrap();
    let path = dir.path().join("graph.redb");
    let index = GraphIndex::open(&path).unwrap();
    (dir, index)
}

fn host_config() -> HostConfig {
    HostConfig {
        store_epoch: 1,
        retention: 64,
        ring_cap: 32,
    }
}

fn check_initial_seed(
    specs: &[TripleSpec],
    target_pred_idx: usize,
    page_size: usize,
) -> Result<(), TestCaseError> {
    let g1 = [1u8; 32];
    let g2 = [2u8; 32];
    let target_pred = PREDICATES[target_pred_idx];

    let (_dir, index) = open_temp_index();
    let triples: Vec<IndexedTriple> = specs
        .iter()
        .enumerate()
        .map(|(i, s)| {
            let rec = u32::try_from(i + 1).unwrap();
            let g = if s.in_g1 { g1 } else { g2 };
            make_triple(
                rec,
                g,
                &format!("s{}", s.subj),
                PREDICATES[s.pred_idx],
                &format!("o{}", s.obj),
            )
        })
        .collect();
    index.rebuild(triples).unwrap();

    let policy = DynamicPolicy::new(BTreeSet::from([g1]), 1, DisclosureProfile::LowDisclosure);
    let ir = GraphQueryIR::new(pattern_for_predicate(g1, target_pred));
    let ir_rows = scan_all_query_ir(&index, &policy, &ir, page_size).unwrap();

    // Unreadable graph g2 must never appear in IR scan results.
    prop_assert!(
        ir_rows.iter().all(|(g, _, _, _)| *g == g1),
        "assertion failed"
    );

    // Seed GraphLiveSubBridge and drain its snapshot.
    let query = core_predicate_query(g1, target_pred);
    let feed = QueryFeed::new(&[9u8; 32], query.clone(), 256);
    let vis_key = feed.vis_key();
    let mut bridge = GraphLiveSubBridge::new(host_config());
    let sub_id = bridge
        .subscribe_pattern(&index, &policy, vis_key, &ir, 32, None, page_size)
        .unwrap();
    let mut bridge_rows = BTreeSet::new();
    drain_bridge_view(&mut bridge, sub_id, &mut bridge_rows);
    prop_assert_eq!(&bridge_rows, &ir_rows);

    // Seed GraphIndexLiveAdapter with the same query.
    let mut adapter = GraphIndexLiveAdapter::new(host_config());
    let (feed_vk, outcome) = adapter
        .register_feed(&index, feed, Box::new(policy), Profile::INITIAL)
        .unwrap();
    prop_assert_eq!(feed_vk, vis_key);
    // Every matching assertion supports a row. Distinct records can project
    // to the same (subject, object), including across IR page boundaries.
    let mut expected = BTreeMap::new();
    for spec in specs
        .iter()
        .filter(|s| s.in_g1 && s.pred_idx == target_pred_idx)
    {
        let key = row_key(&[
            Term::typed(1, format!("s{}", spec.subj).into_bytes()),
            Term::typed(1, format!("o{}", spec.obj).into_bytes()),
        ])
        .unwrap();
        *expected.entry(key).or_insert(0usize) += 1;
    }
    let rows = adapter.driver().feed(&feed_vk).unwrap().rows();
    prop_assert_eq!(outcome.asserted, expected.values().sum::<usize>());
    prop_assert_eq!(rows.len(), ir_rows.len());
    prop_assert_eq!(rows.into_iter().collect::<BTreeMap<_, _>>(), expected);
    Ok(())
}

#[test]
fn two_supports_across_pages_seed_one_visible_row() {
    let spec = TripleSpec {
        in_g1: true,
        subj: 3,
        pred_idx: 0,
        obj: 0,
    };
    check_initial_seed(&[spec.clone(), spec], 0, 1).unwrap();
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(16))]

    #[test]
    fn prop_query_ir_scan_matches_live_sub_bridge_and_live_adapter_initial_seed(
        specs in prop::collection::vec(arb_triple_spec(), 1..=20),
        target_pred_idx in 0usize..3,
        page_size in 1usize..=5,
    ) {
        check_initial_seed(&specs, target_pred_idx, page_size)?;
    }

    #[test]
    fn prop_live_sub_bridge_and_live_adapter_converge_across_random_commits_and_retractions(
        initial_specs in prop::collection::vec(arb_triple_spec(), 1..=10),
        add_specs in prop::collection::vec(arb_triple_spec(), 1..=8),
        retract_mask in prop::collection::vec(any::<bool>(), 1..=10),
    ) {
        let g1 = [11u8; 32];
        let g2 = [22u8; 32];
        let target_pred = PREDICATES[0];

        let (_dir, index) = open_temp_index();
        let mut initial_triples = Vec::with_capacity(initial_specs.len());
        for (i, s) in initial_specs.iter().enumerate() {
            let rec = u32::try_from(i + 1).unwrap();
            let g = if s.in_g1 { g1 } else { g2 };
            initial_triples.push(make_triple(
                rec,
                g,
                &format!("s{}", s.subj),
                PREDICATES[s.pred_idx],
                &format!("o{}", s.obj),
            ));
        }
        index.rebuild(initial_triples.clone()).unwrap();

        let policy = DynamicPolicy::new(BTreeSet::from([g1]), 1, DisclosureProfile::LowDisclosure);
        let ir = GraphQueryIR::new(pattern_for_predicate(g1, target_pred));
        let query = core_predicate_query(g1, target_pred);
        let feed = QueryFeed::new(&[5u8; 32], query, 256);
        let vis_key = feed.vis_key();

        let mut bridge = GraphLiveSubBridge::new(host_config());
        let sub_id = bridge
            .subscribe_pattern(&index, &policy, vis_key, &ir, 64, None, 8)
            .unwrap();
        let mut bridge_rows = BTreeSet::new();
        drain_bridge_view(&mut bridge, sub_id, &mut bridge_rows);

        let mut adapter = GraphIndexLiveAdapter::new(host_config());
        let (feed_vk, _) = adapter
            .register_feed(&index, feed, Box::new(policy.clone()), Profile::INITIAL)
            .unwrap();

        // Commit new assertions batch.
        let base_rec = u32::try_from(initial_triples.len() + 100).unwrap();
        let added: Vec<IndexedTriple> = add_specs
            .iter()
            .enumerate()
            .map(|(i, s)| {
                let rec = base_rec + u32::try_from(i).unwrap();
                let g = if s.in_g1 { g1 } else { g2 };
                make_triple(
                    rec,
                    g,
                    &format!("s{}", s.subj),
                    PREDICATES[s.pred_idx],
                    &format!("o{}", s.obj),
                )
            })
            .collect();
        let add_commit = index
            .commit_batch(
                IndexBatch {
                    triples: added,
                    ..IndexBatch::default()
                },
                IndexDurability::Immediate,
            )
            .unwrap();
        let _ = bridge
            .apply_mutations(vis_key, &add_commit.applied, &add_commit.retracted)
            .unwrap();
        drain_bridge_view(&mut bridge, sub_id, &mut bridge_rows);
        let _ = adapter.on_index_commit(&index, &add_commit).unwrap();

        // Retract a subset of initial triples.
        let mut retractions = Vec::new();
        for (i, triple) in initial_triples.iter().enumerate() {
            if retract_mask.get(i).copied().unwrap_or(false) {
                let mut ret_rec = [0xAAu8; 32];
                ret_rec[..4].copy_from_slice(&u32::try_from(i + 1).unwrap().to_be_bytes());
                retractions.push(RetractionEntry::assertion(triple.graph, triple.key, ret_rec));
            }
        }
        if !retractions.is_empty() {
            let ret_commit = index
                .commit_batch(
                    IndexBatch {
                        retractions,
                        ..IndexBatch::default()
                    },
                    IndexDurability::Immediate,
                )
                .unwrap();
            let _ = bridge
                .apply_mutations(vis_key, &ret_commit.applied, &ret_commit.retracted)
                .unwrap();
            drain_bridge_view(&mut bridge, sub_id, &mut bridge_rows);
            let _ = adapter.on_index_commit(&index, &ret_commit).unwrap();
        }

        let ground_truth = scan_all_query_ir(&index, &policy, &ir, 4).unwrap();
        prop_assert_eq!(&bridge_rows, &ground_truth);
        prop_assert_eq!(
            adapter.driver().feed(&feed_vk).unwrap().rows().len(),
            ground_truth.len()
        );
    }

    #[test]
    fn prop_query_ir_cursor_expires_on_policy_epoch_and_live_adapter_emits_gap_reset(
        count in 3usize..=8,
        initial_gen in 1u64..100,
    ) {
        let g1 = [31u8; 32];
        let (_dir, index) = open_temp_index();
        let triples: Vec<IndexedTriple> = (0..count)
            .map(|i| {
                make_triple(
                    u32::try_from(i + 1).unwrap(),
                    g1,
                    &format!("subj-{i:02}"),
                    "likes",
                    &format!("obj-{i:02}"),
                )
            })
            .collect();
        index.rebuild(triples).unwrap();

        let gen_arc = Arc::new(AtomicU64::new(initial_gen));
        let policy = DynamicPolicy {
            readable: BTreeSet::from([g1]),
            generation: Arc::clone(&gen_arc),
            disclosure: DisclosureProfile::LowDisclosure,
        };
        let ir = GraphQueryIR::new(pattern_for_predicate(g1, "likes"));

        // Page size 1 guarantees a continuation cursor when count >= 3.
        let first_page = ir.scan(&index, &policy, None, 1).unwrap();
        let cursor = first_page.next_cursor.unwrap();

        // Register wire subscriber in GraphIndexLiveAdapter + bridge subscriber.
        let mut adapter = GraphIndexLiveAdapter::new(host_config());
        let sid = adapter.open_session();
        let auth = TestAuthorizer {
            scope: [42u8; 32],
            readable: BTreeSet::from([g1]),
            generation: Arc::clone(&gen_arc),
            max_rows: 128,
        };
        let query = core_predicate_query(g1, "likes");
        let qir_bytes = SubQuerySpec::new(query.clone()).encode().unwrap();
        let reg_bytes = ClientFrame::Register(SubRegister {
            query_ir: qir_bytes,
            cap_proof: b"ok".to_vec(),
            resume: None,
            initial_credits: 16,
            page_rows: 16,
        })
        .encode()
        .unwrap();
        let reg_frames = adapter
            .handle_client_bytes(sid, &index, &auth, &reg_bytes)
            .unwrap();
        prop_assert!(matches!(reg_frames.first(), Some(HostFrame::Registered { .. })), "assertion failed");

        let vis_key = QueryFeed::new(&[42u8; 32], query, 128).vis_key();
        let mut bridge = GraphLiveSubBridge::new(host_config());
        let sub_id = bridge
            .subscribe_pattern(&index, &policy, vis_key, &ir, 16, None, 16)
            .unwrap();
        let mut view = BTreeSet::new();
        drain_bridge_view(&mut bridge, sub_id, &mut view);
        prop_assert_eq!(view.len(), count);

        // Bump policy generation.
        gen_arc.store(initial_gen + 1, Ordering::Relaxed);

        // 1) GraphQueryIR must reject the stale cursor with CursorExpired.
        let err = ir.scan(&index, &policy, Some(&cursor), 1).unwrap_err();
        prop_assert_eq!(err, QueryError::CursorExpired);

        // 2) GraphIndexLiveAdapter::refresh_policies must emit GapReset { PolicyEpoch }.
        let dispatch = adapter.refresh_policies(&index).unwrap();
        let saw_gap = dispatch.frames.iter().any(|(s, frames)| {
            *s == sid
                && frames.iter().any(|f| {
                    matches!(
                        f,
                        HostFrame::GapReset {
                            reason: GapReason::PolicyEpoch,
                            ..
                        }
                    )
                })
        });
        prop_assert!(saw_gap, "assertion failed");

        // 3) GraphLiveSubBridge::bump_policy_epoch must emit SubEvent::GapReset { PolicyEpoch }.
        bridge.bump_policy_epoch(&vis_key);
        let event = bridge.poll(sub_id).unwrap();
        prop_assert!(matches!(
            event,
            SubEvent::GapReset {
                reason: GapReason::PolicyEpoch,
                ..
            }
        ), "assertion failed");
    }

    #[test]
    fn prop_disclosure_profile_and_authorization_fail_closed_across_all_three_modules(
        bad_proof in prop::collection::vec(any::<u8>(), 0..=16).prop_filter("not ok", |b| b.as_slice() != b"ok"),
        garbage_wire in prop::collection::vec(any::<u8>(), 1..=24),
    ) {
        let g_allowed = [51u8; 32];
        let g_denied = [52u8; 32];
        let (_dir, index) = open_temp_index();
        index
            .rebuild([make_triple(1, g_denied, "secret", "likes", "data")])
            .unwrap();

        let disclose_policy = DynamicPolicy::new(
            BTreeSet::from([g_allowed]),
            1,
            DisclosureProfile::DiscloseUnauthorized,
        );
        let low_policy = DynamicPolicy::new(
            BTreeSet::from([g_allowed]),
            1,
            DisclosureProfile::LowDisclosure,
        );
        let ir = GraphQueryIR::new(pattern_for_predicate(g_denied, "likes"));
        let vk: VisKey = QueryFeed::new(&[60u8; 32], core_predicate_query(g_denied, "likes"), 64).vis_key();

        // DiscloseUnauthorized rejects in both GraphQueryIR and GraphLiveSubBridge.
        prop_assert_eq!(
            ir.scan(&index, &disclose_policy, None, 8).unwrap_err(),
            QueryError::UnauthorizedGraph
        );
        let mut bridge_disclose = GraphLiveSubBridge::new(host_config());
        let bridge_err = bridge_disclose
            .subscribe_pattern(&index, &disclose_policy, vk, &ir, 8, None, 8)
            .unwrap_err();
        prop_assert!(matches!(bridge_err, BridgeError::UnauthorizedGraph), "assertion failed");

        // LowDisclosure returns empty results in both GraphQueryIR and GraphLiveSubBridge.
        let low_page = ir.scan(&index, &low_policy, None, 8).unwrap();
        prop_assert!(low_page.rows.is_empty(), "assertion failed");
        let mut bridge_low = GraphLiveSubBridge::new(host_config());
        let sub_id = bridge_low
            .subscribe_pattern(&index, &low_policy, vk, &ir, 8, None, 8)
            .unwrap();
        let mut low_rows = BTreeSet::new();
        drain_bridge_view(&mut bridge_low, sub_id, &mut low_rows);
        prop_assert!(low_rows.is_empty(), "assertion failed");

        // GraphIndexLiveAdapter refuses unauthorized cap_proof and malformed wire bytes.
        let mut adapter = GraphIndexLiveAdapter::new(host_config());
        let sid = adapter.open_session();
        let auth = TestAuthorizer {
            scope: [60u8; 32],
            readable: BTreeSet::from([g_allowed]),
            generation: Arc::new(AtomicU64::new(1)),
            max_rows: 64,
        };
        let qir_bytes = SubQuerySpec::new(core_predicate_query(g_allowed, "likes"))
            .encode()
            .unwrap();
        let unauth_frame = ClientFrame::Register(SubRegister {
            query_ir: qir_bytes,
            cap_proof: bad_proof,
            resume: None,
            initial_credits: 8,
            page_rows: 8,
        })
        .encode()
        .unwrap();
        let refused = adapter
            .handle_client_bytes(sid, &index, &auth, &unauth_frame)
            .unwrap();
        prop_assert!(matches!(
            refused.as_slice(),
            [HostFrame::Refused {
                sub_id: None,
                refusal: Refusal::Unavailable,
            }]
        ), "assertion failed");

        if ClientFrame::decode(&garbage_wire).is_err() {
            let malformed = adapter
                .handle_client_bytes(sid, &index, &auth, &garbage_wire)
                .unwrap();
            prop_assert!(matches!(
                malformed.as_slice(),
                [HostFrame::Refused {
                    sub_id: None,
                    refusal: Refusal::Malformed,
                }]
            ), "assertion failed");
        }
    }

    #[test]
    fn prop_vis_key_pattern_mismatch_and_session_lifecycle_cleanup(
        p1_idx in 0usize..3,
        delta in 1usize..=2,
    ) {
        let p2_idx = (p1_idx + delta) % PREDICATES.len();
        let g1 = [71u8; 32];
        let (_dir, index) = open_temp_index();
        index
            .rebuild([make_triple(1, g1, "a", PREDICATES[p1_idx], "b")])
            .unwrap();

        let policy = DynamicPolicy::new(BTreeSet::from([g1]), 1, DisclosureProfile::LowDisclosure);
        let ir1 = GraphQueryIR::new(pattern_for_predicate(g1, PREDICATES[p1_idx]));
        let ir2 = GraphQueryIR::new(pattern_for_predicate(g1, PREDICATES[p2_idx]));
        let shared_vk = QueryFeed::new(&[77u8; 32], core_predicate_query(g1, PREDICATES[p1_idx]), 64).vis_key();

        let mut bridge = GraphLiveSubBridge::new(host_config());
        let _sub1 = bridge
            .subscribe_pattern(&index, &policy, shared_vk, &ir1, 8, None, 8)
            .unwrap();
        let mismatch = bridge
            .subscribe_pattern(&index, &policy, shared_vk, &ir2, 8, None, 8)
            .unwrap_err();
        prop_assert!(matches!(mismatch, BridgeError::VisKeyPatternMismatch), "assertion failed");

        // Session open -> register -> close -> duplicate close -> unknown session error.
        let mut adapter = GraphIndexLiveAdapter::new(host_config());
        let sid = adapter.open_session();
        let auth = TestAuthorizer {
            scope: [77u8; 32],
            readable: BTreeSet::from([g1]),
            generation: Arc::new(AtomicU64::new(1)),
            max_rows: 64,
        };
        let qir_bytes = SubQuerySpec::new(core_predicate_query(g1, PREDICATES[p1_idx]))
            .encode()
            .unwrap();
        let reg_bytes = ClientFrame::Register(SubRegister {
            query_ir: qir_bytes,
            cap_proof: b"ok".to_vec(),
            resume: None,
            initial_credits: 8,
            page_rows: 8,
        })
        .encode()
        .unwrap();
        let frames = adapter
            .handle_client_bytes(sid, &index, &auth, &reg_bytes)
            .unwrap();
        prop_assert!(matches!(frames.first(), Some(HostFrame::Registered { .. })), "assertion failed");

        prop_assert!(adapter.close_session(sid), "assertion failed");
        prop_assert!(!adapter.close_session(sid), "assertion failed");
        let err = adapter
            .handle_client_bytes(sid, &index, &auth, &reg_bytes)
            .unwrap_err();
        prop_assert!(matches!(err, LiveFeedError::UnknownSession(id) if id == sid), "assertion failed");
    }

    #[test]
    fn prop_index_masked_matrix_staleness_and_vis_key_revocation(
        specs in prop::collection::vec(arb_triple_spec(), 1..=8),
        base_gen in 1u64..50,
    ) {
        let g1 = [81u8; 32];
        let (_dir, index) = open_temp_index();
        let triples: Vec<IndexedTriple> = specs
            .iter()
            .enumerate()
            .map(|(i, s)| {
                make_triple(
                    u32::try_from(i + 1).unwrap(),
                    g1,
                    &format!("s{}", s.subj),
                    PREDICATES[s.pred_idx],
                    &format!("o{}", s.obj),
                )
            })
            .collect();
        index.rebuild(triples).unwrap();

        let p1 = DynamicPolicy::new(BTreeSet::from([g1]), base_gen, DisclosureProfile::LowDisclosure);
        let p2 = DynamicPolicy::new(BTreeSet::from([g1]), base_gen + 1, DisclosureProfile::LowDisclosure);
        let scope = VisibilityScope::new([LogicalGraphId::new(g1)]);

        let mask = IndexMaskedMatrix::build(&index, &p1, &scope).unwrap();
        prop_assert!(mask.ensure_fresh(&index, &p1).is_ok(), "assertion failed");
        prop_assert!(matches!(
            mask.ensure_fresh(&index, &p2),
            Err(LiveFeedError::StaleMask)
        ), "assertion failed");

        // Revoke vis_key and verify Terminated { EndReason::Revoked } delivery.
        let mut adapter = GraphIndexLiveAdapter::new(host_config());
        let sid = adapter.open_session();
        let auth = TestAuthorizer {
            scope: [88u8; 32],
            readable: BTreeSet::from([g1]),
            generation: Arc::new(AtomicU64::new(base_gen)),
            max_rows: 128,
        };
        let query = core_predicate_query(g1, "likes");
        let vk = QueryFeed::new(&[88u8; 32], query.clone(), 128).vis_key();
        let qir_bytes = SubQuerySpec::new(query).encode().unwrap();
        let reg_bytes = ClientFrame::Register(SubRegister {
            query_ir: qir_bytes,
            cap_proof: b"ok".to_vec(),
            resume: None,
            initial_credits: 16,
            page_rows: 16,
        })
        .encode()
        .unwrap();
        let reg_frames = adapter
            .handle_client_bytes(sid, &index, &auth, &reg_bytes)
            .unwrap();
        let HostFrame::Registered { sub_id } = reg_frames[0] else {
            panic!("expected Registered frame");
        };

        let revoked = adapter.revoke_vis_key(&vk);
        let saw_revoked = revoked.iter().any(|(s, frames)| {
            *s == sid
                && frames.iter().any(|f| {
                    matches!(
                        f,
                        HostFrame::Terminated {
                            sub_id: id,
                            reason: EndReason::Revoked,
                        } if *id == sub_id
                    )
                })
        });
        prop_assert!(saw_revoked, "assertion failed");
        prop_assert!(adapter.revoke_vis_key(&vk).is_empty(), "assertion failed");
    }
}
