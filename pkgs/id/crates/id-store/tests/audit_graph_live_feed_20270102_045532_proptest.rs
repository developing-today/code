#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, missing_docs)]
//! Complementary property-based audit tests for `id_store::graph_live_feed`.
//!
//! Validates incremental `on_index_commit` isolation and delta delivery
//! (insert + retract), malformed CBOR term rejection in both `on_index_commit`
//! and `IndexMaskedMatrix::build`, policy-epoch `GapReset` dispatch via
//! `refresh_policies`, direct `register_feed` / `revoke_vis_key` driver
//! accounting, and `LiveFeedError::Sub` classification stability.

use std::collections::BTreeSet;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use id_core::graph::accelerator::VisibilityScope;
use id_core::graph::live_query::{QueryFeed, SubQuerySpec};
use id_core::graph::live_sub::{DeltaOp, EndReason, GapReason, HostConfig, SubError};
use id_core::graph::live_sub_wire::{ClientFrame, HostFrame, SubRegister};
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
use proptest::prelude::*;
use tempfile::tempdir;

struct AtomicEpochPolicy {
    graphs: BTreeSet<[u8; 32]>,
    epoch: Arc<AtomicU64>,
}

impl GraphReadPolicy for AtomicEpochPolicy {
    fn may_read(&self, g: &LogicalGraphId) -> bool {
        self.graphs.contains(g.as_bytes())
    }

    fn authority_generation(&self) -> u64 {
        self.epoch.load(Ordering::Relaxed)
    }

    fn disclosure_profile(&self) -> DisclosureProfile {
        DisclosureProfile::LowDisclosure
    }
}

struct SharedEpochAuthorizer {
    scope: [u8; 32],
    graphs: BTreeSet<[u8; 32]>,
    epoch: Arc<AtomicU64>,
    max_rows: usize,
}

impl LiveSubAuthorizer for SharedEpochAuthorizer {
    fn authorize(&self, _spec: &SubQuerySpec, cap: &[u8]) -> Option<AuthorizedSubscription> {
        (cap == b"allow").then(|| AuthorizedSubscription {
            scope: self.scope,
            policy: Box::new(AtomicEpochPolicy {
                graphs: self.graphs.clone(),
                epoch: Arc::clone(&self.epoch),
            }),
            profile: Profile::INITIAL,
            max_rows: self.max_rows,
        })
    }
}

fn make_term(label: &str) -> Term {
    Term::typed(1, label.as_bytes().to_vec())
}

fn make_indexed(
    rec: u8,
    idx_num: u32,
    graph: [u8; 32],
    s: &str,
    p: &str,
    o: &str,
) -> Result<IndexedTriple, TestCaseError> {
    let subject = make_term(s)
        .to_bytes()
        .map_err(|err| TestCaseError::fail(format!("encode subject: {err}")))?;
    let predicate = make_term(p)
        .to_bytes()
        .map_err(|err| TestCaseError::fail(format!("encode predicate: {err}")))?;
    let object = make_term(o)
        .to_bytes()
        .map_err(|err| TestCaseError::fail(format!("encode object: {err}")))?;
    Ok(IndexedTriple {
        key: AssertionKey {
            record: [rec; 32],
            index: idx_num,
        },
        graph,
        subject,
        predicate,
        object,
    })
}

fn build_rel_query() -> Result<Query, TestCaseError> {
    let s = Variable::new("s").map_err(|err| TestCaseError::fail(format!("var s: {err}")))?;
    let o = Variable::new("o").map_err(|err| TestCaseError::fail(format!("var o: {err}")))?;
    Ok(Query {
        patterns: vec![TriplePattern {
            graph: None,
            subject: Some(TermPattern::Var(s)),
            predicate: Some(TermPattern::Exact(make_term("rel"))),
            object: Some(TermPattern::Var(o.clone())),
        }],
        projection: vec![o],
        limit: None,
        cursor: None,
    })
}

fn default_host_config() -> HostConfig {
    HostConfig {
        store_epoch: 1,
        retention: 16,
        ring_cap: 8,
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    #[test]
    fn on_index_commit_rejects_malformed_cbor_terms(
        bad_bytes in prop::collection::vec(any::<u8>(), 0..=48),
        slot in 0u8..3u8,
        rec in 1u8..=200u8,
    ) {
        prop_assume!(Term::from_bytes(&bad_bytes).is_err());

        let dir = tempdir().map_err(|err| TestCaseError::fail(format!("tempdir: {err}")))?;
        let index = GraphIndex::open(dir.path().join("idx.redb"))
            .map_err(|err| TestCaseError::fail(format!("open index: {err}")))?;
        let mut adapter = GraphIndexLiveAdapter::new(default_host_config());

        let g1 = [1u8; 32];
        // A fresh GraphIndex file has no tables until rebuild runs
        // (graph_index/mod.rs open docs); seed it like every sibling test.
        index
            .rebuild([make_indexed(0, 0, g1, "seed_s", "rel", "seed_o")?])
            .map_err(|err| TestCaseError::fail(format!("rebuild seed: {err}")))?;
        let mut triple = make_indexed(rec, 0, g1, "alice", "rel", "bob")?;
        match slot {
            0 => triple.subject = bad_bytes,
            1 => triple.predicate = bad_bytes,
            _ => triple.object = bad_bytes,
        }

        let commit = index
            .commit_batch(
                IndexBatch {
                    triples: vec![triple],
                    ..IndexBatch::default()
                },
                IndexDurability::Immediate,
            )
            .map_err(|err| TestCaseError::fail(format!("commit malformed triple: {err}")))?;

        let err = adapter.on_index_commit(&index, &commit);
        match err {
            Err(LiveFeedError::InvalidTermEncoding) => {
                prop_assert_eq!(LiveFeedError::InvalidTermEncoding.class(), "invalid_term_encoding");
                let rendered = format!("{}", LiveFeedError::InvalidTermEncoding);
                prop_assert!(!rendered.is_empty());
            }
            other => {
                return Err(TestCaseError::fail(format!(
                    "expected InvalidTermEncoding, got {other:?}"
                )));
            }
        }
    }

    #[test]
    fn unauthorized_graph_commits_stay_silent_while_authorized_insert_and_retract_deliver_deltas(
        scope_byte in any::<u8>(),
        rec_unauth in 1u8..=80u8,
        rec_auth in 81u8..=160u8,
    ) {
        let dir = tempdir().map_err(|err| TestCaseError::fail(format!("tempdir: {err}")))?;
        let index = GraphIndex::open(dir.path().join("idx.redb"))
            .map_err(|err| TestCaseError::fail(format!("open index: {err}")))?;
        let g1 = [1u8; 32];
        let g2 = [2u8; 32];
        let seed = make_indexed(200, 0, g1, "seed_s", "rel", "seed_o")?;
        index
            .rebuild([seed])
            .map_err(|err| TestCaseError::fail(format!("rebuild seed: {err}")))?;

        let mut adapter = GraphIndexLiveAdapter::new(default_host_config());
        let sid = adapter.open_session();
        let scope = [scope_byte; 32];
        let epoch = Arc::new(AtomicU64::new(1));
        let auth = SharedEpochAuthorizer {
            scope,
            graphs: BTreeSet::from([g1]),
            epoch: Arc::clone(&epoch),
            max_rows: 64,
        };

        let query = build_rel_query()?;
        let vis_key = QueryFeed::new(&scope, query.clone(), 64).vis_key();
        let qir = SubQuerySpec::new(query)
            .encode()
            .map_err(|err| TestCaseError::fail(format!("encode SubQuerySpec: {err}")))?;

        let reg_frames = adapter
            .handle_client_frame(
                sid,
                &index,
                &auth,
                ClientFrame::Register(SubRegister {
                    query_ir: qir,
                    cap_proof: b"allow".to_vec(),
                    resume: None,
                    initial_credits: 16,
                    page_rows: 16,
                }),
            )
            .map_err(|err| TestCaseError::fail(format!("register frame: {err}")))?;
        let sub_id = reg_frames
            .iter()
            .find_map(|f| match f {
                HostFrame::Registered { sub_id } => Some(*sub_id),
                _ => None,
            })
            .ok_or_else(|| TestCaseError::fail("expected Registered frame"))?;

        let seq_before = adapter.head(&vis_key).log_seq;

        let hidden_commit = index
            .commit_batch(
                IndexBatch {
                    triples: vec![make_indexed(rec_unauth, 0, g2, "hidden_s", "rel", "hidden_o")?],
                    ..IndexBatch::default()
                },
                IndexDurability::Immediate,
            )
            .map_err(|err| TestCaseError::fail(format!("commit hidden graph: {err}")))?;
        let hidden_dispatch = adapter
            .on_index_commit(&index, &hidden_commit)
            .map_err(|err| TestCaseError::fail(format!("dispatch hidden commit: {err}")))?;
        prop_assert!(hidden_dispatch.frames.is_empty());
        prop_assert_eq!(adapter.head(&vis_key).log_seq, seq_before);

        let visible_commit = index
            .commit_batch(
                IndexBatch {
                    triples: vec![make_indexed(rec_auth, 0, g1, "vis_s", "rel", "vis_o")?],
                    ..IndexBatch::default()
                },
                IndexDurability::Immediate,
            )
            .map_err(|err| TestCaseError::fail(format!("commit visible graph: {err}")))?;
        let insert_dispatch = adapter
            .on_index_commit(&index, &visible_commit)
            .map_err(|err| TestCaseError::fail(format!("dispatch visible insert: {err}")))?;
        prop_assert!(
            insert_dispatch.frames.iter().any(|(got_sid, frames)| {
                *got_sid == sid
                    && frames.iter().any(|f| matches!(
                        f,
                        HostFrame::Delta { sub_id: got_sub, batch, .. }
                            if *got_sub == sub_id
                                && batch.ops.iter().any(|op| matches!(op, DeltaOp::Insert { .. }))
                    ))
            }),
            "expected Insert delta for authorized graph commit"
        );
        let seq_after_insert = adapter.head(&vis_key).log_seq;
        prop_assert!(seq_after_insert > seq_before);

        let retract_commit = index
            .commit_batch(
                IndexBatch {
                    retractions: vec![RetractionEntry::assertion(
                        g1,
                        AssertionKey {
                            record: [rec_auth; 32],
                            index: 0,
                        },
                        [250u8; 32],
                    )],
                    ..IndexBatch::default()
                },
                IndexDurability::Immediate,
            )
            .map_err(|err| TestCaseError::fail(format!("commit retraction: {err}")))?;
        let retract_dispatch = adapter
            .on_index_commit(&index, &retract_commit)
            .map_err(|err| TestCaseError::fail(format!("dispatch retraction: {err}")))?;
        prop_assert!(
            retract_dispatch.frames.iter().any(|(got_sid, frames)| {
                *got_sid == sid
                    && frames.iter().any(|f| matches!(
                        f,
                        HostFrame::Delta { sub_id: got_sub, batch, .. }
                            if *got_sub == sub_id
                                && batch.ops.iter().any(|op| matches!(op, DeltaOp::Retract { .. }))
                    ))
            }),
            "expected Retract delta for authorized graph retraction"
        );
        prop_assert!(adapter.head(&vis_key).log_seq > seq_after_insert);
    }

    #[test]
    fn refresh_policies_emits_gap_reset_only_when_epoch_advances(
        initial_epoch in 1u64..=1_000u64,
        epoch_step in 1u64..=50u64,
        scope_byte in any::<u8>(),
    ) {
        let dir = tempdir().map_err(|err| TestCaseError::fail(format!("tempdir: {err}")))?;
        let index = GraphIndex::open(dir.path().join("idx.redb"))
            .map_err(|err| TestCaseError::fail(format!("open index: {err}")))?;
        let g1 = [1u8; 32];
        index
            .rebuild([make_indexed(1, 0, g1, "a", "rel", "b")?])
            .map_err(|err| TestCaseError::fail(format!("rebuild index: {err}")))?;

        let mut adapter = GraphIndexLiveAdapter::new(default_host_config());
        let sid = adapter.open_session();
        let epoch = Arc::new(AtomicU64::new(initial_epoch));
        let auth = SharedEpochAuthorizer {
            scope: [scope_byte; 32],
            graphs: BTreeSet::from([g1]),
            epoch: Arc::clone(&epoch),
            max_rows: 32,
        };

        let query = build_rel_query()?;
        let qir = SubQuerySpec::new(query)
            .encode()
            .map_err(|err| TestCaseError::fail(format!("encode SubQuerySpec: {err}")))?;
        let reg_frames = adapter
            .handle_client_frame(
                sid,
                &index,
                &auth,
                ClientFrame::Register(SubRegister {
                    query_ir: qir,
                    cap_proof: b"allow".to_vec(),
                    resume: None,
                    initial_credits: 8,
                    page_rows: 8,
                }),
            )
            .map_err(|err| TestCaseError::fail(format!("register frame: {err}")))?;
        let sub_id = reg_frames
            .iter()
            .find_map(|f| match f {
                HostFrame::Registered { sub_id } => Some(*sub_id),
                _ => None,
            })
            .ok_or_else(|| TestCaseError::fail("expected Registered frame"))?;

        let noop_refresh = adapter
            .refresh_policies(&index)
            .map_err(|err| TestCaseError::fail(format!("noop refresh_policies: {err}")))?;
        prop_assert!(noop_refresh.frames.is_empty());

        epoch.store(initial_epoch.saturating_add(epoch_step), Ordering::Relaxed);
        let bumped_refresh = adapter
            .refresh_policies(&index)
            .map_err(|err| TestCaseError::fail(format!("bumped refresh_policies: {err}")))?;
        prop_assert!(
            bumped_refresh.frames.iter().any(|(got_sid, frames)| {
                *got_sid == sid
                    && frames.iter().any(|f| matches!(
                        f,
                        HostFrame::GapReset {
                            sub_id: got_sub,
                            reason: GapReason::PolicyEpoch,
                            ..
                        } if *got_sub == sub_id
                    ))
            }),
            "expected GapReset::PolicyEpoch after epoch increment"
        );
    }

    #[test]
    fn register_feed_direct_and_revoke_vis_key_tracks_driver_feed_count(
        scope_bytes in prop::collection::btree_set(any::<u8>(), 1..=6),
    ) {
        let dir = tempdir().map_err(|err| TestCaseError::fail(format!("tempdir: {err}")))?;
        let index = GraphIndex::open(dir.path().join("idx.redb"))
            .map_err(|err| TestCaseError::fail(format!("open index: {err}")))?;
        let g1 = [1u8; 32];
        index
            .rebuild([make_indexed(1, 0, g1, "s", "rel", "o")?])
            .map_err(|err| TestCaseError::fail(format!("rebuild index: {err}")))?;

        let mut adapter = GraphIndexLiveAdapter::new(default_host_config());
        let query = build_rel_query()?;
        let mut keys = Vec::with_capacity(scope_bytes.len());

        for (i, sb) in scope_bytes.into_iter().enumerate() {
            let scope = [sb; 32];
            let feed = QueryFeed::new(&scope, query.clone(), 32);
            let policy = Box::new(AtomicEpochPolicy {
                graphs: BTreeSet::from([g1]),
                epoch: Arc::new(AtomicU64::new(1)),
            });
            let (vk, _) = adapter
                .register_feed(&index, feed, policy, Profile::INITIAL)
                .map_err(|err| TestCaseError::fail(format!("register_feed: {err}")))?;
            keys.push(vk);
            prop_assert_eq!(adapter.driver().feed_count(), i + 1);
        }

        for vk in &keys {
            let revoked = adapter.revoke_vis_key(vk);
            prop_assert!(revoked.is_empty());
        }
        prop_assert_eq!(adapter.driver().feed_count(), 0);
    }

    #[test]
    fn index_masked_matrix_isolates_unreadable_graphs_and_rejects_malformed_in_scope_terms(
        bad_bytes in prop::collection::vec(any::<u8>(), 0..=32),
        rec_g2 in 10u8..=90u8,
    ) {
        prop_assume!(Term::from_bytes(&bad_bytes).is_err());

        let dir = tempdir().map_err(|err| TestCaseError::fail(format!("tempdir: {err}")))?;
        let index = GraphIndex::open(dir.path().join("idx.redb"))
            .map_err(|err| TestCaseError::fail(format!("open index: {err}")))?;
        let g1 = [1u8; 32];
        let g2 = [2u8; 32];
        index
            .rebuild([make_indexed(1, 0, g1, "a", "rel", "b")?])
            .map_err(|err| TestCaseError::fail(format!("rebuild g1: {err}")))?;

        let policy = AtomicEpochPolicy {
            graphs: BTreeSet::from([g1]),
            epoch: Arc::new(AtomicU64::new(7)),
        };
        let scope = VisibilityScope::new([LogicalGraphId::new(g1)]);
        let mask = IndexMaskedMatrix::build(&index, &policy, &scope)
            .map_err(|err| TestCaseError::fail(format!("build initial mask: {err}")))?;

        index
            .commit_batch(
                IndexBatch {
                    triples: vec![make_indexed(rec_g2, 0, g2, "other_s", "rel", "other_o")?],
                    ..IndexBatch::default()
                },
                IndexDurability::Immediate,
            )
            .map_err(|err| TestCaseError::fail(format!("commit unreadable g2: {err}")))?;
        prop_assert!(mask.ensure_fresh(&index, &policy).is_ok());

        let mut bad_triple = make_indexed(200, 0, g1, "bad_s", "rel", "bad_o")?;
        bad_triple.object = bad_bytes;
        index
            .commit_batch(
                IndexBatch {
                    triples: vec![bad_triple],
                    ..IndexBatch::default()
                },
                IndexDurability::Immediate,
            )
            .map_err(|err| TestCaseError::fail(format!("commit malformed g1: {err}")))?;

        let rebuild_err = IndexMaskedMatrix::build(&index, &policy, &scope);
        prop_assert!(matches!(rebuild_err, Err(LiveFeedError::InvalidTermEncoding)));
    }

    #[test]
    fn live_feed_error_sub_variants_class_and_display_are_stable(
        seq in any::<u64>(),
        cursor in any::<u64>(),
        head in any::<u64>(),
    ) {
        let dir = tempdir().map_err(|err| TestCaseError::fail(format!("tempdir: {err}")))?;
        let index = GraphIndex::open(dir.path().join("idx.redb"))
            .map_err(|err| TestCaseError::fail(format!("open index: {err}")))?;
        let g1 = [1u8; 32];
        index
            .rebuild([make_indexed(1, 0, g1, "s", "rel", "o")?])
            .map_err(|err| TestCaseError::fail(format!("rebuild: {err}")))?;

        let mut adapter = GraphIndexLiveAdapter::new(default_host_config());
        let sid = adapter.open_session();
        let auth = SharedEpochAuthorizer {
            scope: [5u8; 32],
            graphs: BTreeSet::from([g1]),
            epoch: Arc::new(AtomicU64::new(1)),
            max_rows: 16,
        };
        let qir = SubQuerySpec::new(build_rel_query()?)
            .encode()
            .map_err(|err| TestCaseError::fail(format!("encode: {err}")))?;
        let frames = adapter
            .handle_client_frame(
                sid,
                &index,
                &auth,
                ClientFrame::Register(SubRegister {
                    query_ir: qir,
                    cap_proof: b"allow".to_vec(),
                    resume: None,
                    initial_credits: 4,
                    page_rows: 4,
                }),
            )
            .map_err(|err| TestCaseError::fail(format!("register: {err}")))?;
        let sub_id = frames
            .iter()
            .find_map(|f| match f {
                HostFrame::Registered { sub_id } => Some(*sub_id),
                _ => None,
            })
            .ok_or_else(|| TestCaseError::fail("expected Registered"))?;

        let cases = [
            (LiveFeedError::from(SubError::UnknownSub(sub_id)), "unknown_sub"),
            (LiveFeedError::from(SubError::CursorMismatch(seq)), "cursor_mismatch"),
            (
                LiveFeedError::from(SubError::CursorAhead { cursor, head }),
                "cursor_ahead",
            ),
            (LiveFeedError::from(SubError::EmptyPage), "empty_page"),
        ];
        for (err, expected_class) in cases {
            prop_assert_eq!(err.class(), expected_class);
            let rendered = format!("{err}");
            prop_assert!(!rendered.is_empty());
        }

        let revoked = adapter.revoke_sub(sub_id);
        let revoked_matched = matches!(
            revoked,
            Some((got_sid, ref fs))
                if got_sid == sid
                    && fs.iter().any(|f| matches!(
                        f,
                        HostFrame::Terminated {
                            sub_id: got_sub,
                            reason: EndReason::Revoked
                        } if *got_sub == sub_id
                    ))
        );
        prop_assert!(revoked_matched);
    }
}
