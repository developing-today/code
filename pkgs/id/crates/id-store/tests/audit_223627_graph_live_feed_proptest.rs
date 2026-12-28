//! Property-based audit suite for `id_store::graph_live_feed`.
//!
//! Run telemetry:
//! - Active runtime model: Gemini (runtime only exposes generic name `Gemini`)
//! - UTC timestamp: 2026-12-24T22:36:27Z
//! - Local timestamp: 2026-12-24T16:36:27-06:00 (America/Chicago)
//! - Target module: `pkgs/id/crates/id-store/src/graph_live_feed.rs`
//!
//! Invariants covered:
//! 1. Session handles are unique and monotonic; closing a session succeeds once
//!    and rejects subsequent client frames with `LiveFeedError::UnknownSession`.
//! 2. Unauthorized `cap_proof` values are always refused with `Refusal::Unavailable`.
//! 3. Authorized snapshot seeding and live `on_index_commit` deltas enforce
//!    strict graph visibility isolation (zero leakage from unauthorized graphs).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeSet;

use id_core::graph::live_query::SubQuerySpec;
use id_core::graph::live_sub::{DeltaOp, HostConfig};
use id_core::graph::live_sub_wire::{ClientFrame, HostFrame, Refusal, SubRegister};
use id_core::graph::query::{
    DisclosureProfile, GraphReadPolicy, Profile, Query, TermPattern, TriplePattern, Variable,
};
use id_core::graph::term::Term;
use id_core::signed_envelope::LogicalGraphId;
use id_store::graph_index::{AssertionKey, GraphIndex, IndexBatch, IndexDurability, IndexedTriple};
use id_store::graph_live_feed::{
    AuthorizedSubscription, GraphIndexLiveAdapter, LiveFeedError, LiveSubAuthorizer,
};
use proptest::prelude::*;
use tempfile::tempdir;

fn term(s: &str) -> Term {
    Term::typed(1, s.as_bytes().to_vec())
}

fn triple(rec: u8, g: [u8; 32], s: &str, p: &str, o: &str) -> IndexedTriple {
    IndexedTriple {
        key: AssertionKey {
            record: [rec; 32],
            index: 0,
        },
        graph: g,
        subject: term(s).to_bytes().unwrap(),
        predicate: term(p).to_bytes().unwrap(),
        object: term(o).to_bytes().unwrap(),
    }
}

struct SetPolicy(BTreeSet<[u8; 32]>, u64);

impl GraphReadPolicy for SetPolicy {
    fn may_read(&self, g: &LogicalGraphId) -> bool {
        self.0.contains(g.as_bytes())
    }
    fn authority_generation(&self) -> u64 {
        self.1
    }
    fn disclosure_profile(&self) -> DisclosureProfile {
        DisclosureProfile::LowDisclosure
    }
}

struct FixedAuth([u8; 32], BTreeSet<[u8; 32]>, u64);

impl LiveSubAuthorizer for FixedAuth {
    fn authorize(&self, _spec: &SubQuerySpec, cap: &[u8]) -> Option<AuthorizedSubscription> {
        (cap == b"ok").then(|| AuthorizedSubscription {
            scope: self.0,
            policy: Box::new(SetPolicy(self.1.clone(), self.2)),
            profile: Profile::INITIAL,
            max_rows: 100,
        })
    }
}

fn likes_query_ir() -> Vec<u8> {
    let s = Variable::new("s").unwrap();
    let o = Variable::new("o").unwrap();
    let query = Query {
        patterns: vec![TriplePattern {
            graph: None,
            subject: Some(TermPattern::Var(s)),
            predicate: Some(TermPattern::Exact(term("likes"))),
            object: Some(TermPattern::Var(o.clone())),
        }],
        projection: vec![o],
        limit: None,
        cursor: None,
    };
    SubQuerySpec::new(query).encode().unwrap()
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(16))]

    #[test]
    fn session_lifecycle_and_unknown_session_rejection(
        session_count in 1usize..=8,
    ) {
        let dir = tempdir().unwrap();
        let index = GraphIndex::open(dir.path().join("idx.redb")).unwrap();
        let mut adapter = GraphIndexLiveAdapter::new(HostConfig {
            store_epoch: 1,
            retention: 16,
            ring_cap: 8,
        });
        let auth = FixedAuth([7u8; 32], BTreeSet::from([[1u8; 32]]), 1);

        let mut handles = Vec::with_capacity(session_count);
        for _ in 0..session_count {
            handles.push(adapter.open_session());
        }
        for pair in handles.windows(2) {
            prop_assert!(pair[0] < pair[1]);
        }

        for &sid in &handles {
            prop_assert!(adapter.close_session(sid));
            prop_assert!(!adapter.close_session(sid));
            let err = adapter
                .handle_client_bytes(sid, &index, &auth, &[])
                .unwrap_err();
            prop_assert!(matches!(err, LiveFeedError::UnknownSession(id) if id == sid));
            prop_assert_eq!(err.class(), "unknown_session");
        }
    }

    #[test]
    fn visibility_isolation_across_snapshot_and_live_commits(
        visible_count in 1usize..=5,
        hidden_count in 1usize..=5,
        bad_cap in prop::collection::vec(any::<u8>(), 0..=8)
            .prop_filter("must not equal ok", |b| b.as_slice() != b"ok"),
    ) {
        let dir = tempdir().unwrap();
        let index = GraphIndex::open(dir.path().join("vis.redb")).unwrap();
        let (g_vis, g_hid) = ([1u8; 32], [2u8; 32]);

        let mut initial = Vec::with_capacity(visible_count + hidden_count);
        for i in 0..visible_count {
            initial.push(triple(
                (i + 1) as u8,
                g_vis,
                &format!("u{i}"),
                "likes",
                &format!("vis-{i}"),
            ));
        }
        for i in 0..hidden_count {
            initial.push(triple(
                (100 + i) as u8,
                g_hid,
                &format!("h{i}"),
                "likes",
                &format!("hid-{i}"),
            ));
        }
        index.rebuild(initial).unwrap();

        let mut adapter = GraphIndexLiveAdapter::new(HostConfig {
            store_epoch: 1,
            retention: 16,
            ring_cap: 16,
        });
        let sid = adapter.open_session();
        let auth = FixedAuth([9u8; 32], BTreeSet::from([g_vis]), 4);
        let qir = likes_query_ir();

        let denied = adapter
            .handle_client_bytes(
                sid,
                &index,
                &auth,
                &ClientFrame::Register(SubRegister {
                    query_ir: qir.clone(),
                    cap_proof: bad_cap,
                    resume: None,
                    initial_credits: 8,
                    page_rows: 16,
                })
                .encode()
                .unwrap(),
            )
            .unwrap();
        prop_assert!(matches!(
            denied.as_slice(),
            [HostFrame::Refused {
                refusal: Refusal::Unavailable,
                ..
            }]
        ), "expected HostFrame::Refused");

        let reg = adapter
            .handle_client_bytes(
                sid,
                &index,
                &auth,
                &ClientFrame::Register(SubRegister {
                    query_ir: qir,
                    cap_proof: b"ok".to_vec(),
                    resume: None,
                    initial_credits: 8,
                    page_rows: 16,
                })
                .encode()
                .unwrap(),
            )
            .unwrap();
        prop_assert!(matches!(reg.first(), Some(HostFrame::Registered { .. })), "expected HostFrame::Registered");
        prop_assert!(matches!(
            reg.get(1),
            Some(HostFrame::SnapshotPage {
                rows,
                watermark,
                complete: true,
                ..
            }) if rows.len() == visible_count && watermark.policy_epoch == 4
        ), "expected HostFrame::SnapshotPage");

        let hidden_commit = index
            .commit_batch(
                IndexBatch {
                    triples: vec![triple(200, g_hid, "m", "likes", "secret")],
                    ..IndexBatch::default()
                },
                IndexDurability::Immediate,
            )
            .unwrap();
        let hidden_dispatch = adapter.on_index_commit(&index, &hidden_commit).unwrap();
        prop_assert!(hidden_dispatch.frames.is_empty());

        let visible_commit = index
            .commit_batch(
                IndexBatch {
                    triples: vec![triple(201, g_vis, "z", "likes", "tea-new")],
                    ..IndexBatch::default()
                },
                IndexDurability::Immediate,
            )
            .unwrap();
        let visible_dispatch = adapter.on_index_commit(&index, &visible_commit).unwrap();
        prop_assert_eq!(visible_dispatch.frames.len(), 1);
        prop_assert!(matches!(
            &visible_dispatch.frames[0].1[0],
            HostFrame::Delta { batch, .. }
                if matches!(batch.ops.as_slice(), [DeltaOp::Insert { .. }])
        ), "expected HostFrame::Delta");
    }
}
