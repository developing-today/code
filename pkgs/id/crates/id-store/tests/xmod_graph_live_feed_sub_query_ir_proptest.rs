//! Cross-module property-based integration tests covering `graph_query_ir`,
//! `graph_live_sub`, and `graph_live_feed`.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeSet;
use std::sync::atomic::{AtomicU64, Ordering};

use id_core::graph::accelerator::VisibilityScope;
use id_core::graph::live_query::{QueryFeed, SubQuerySpec};
use id_core::graph::live_sub::{DeltaOp, EndReason, HostConfig, SubEvent};
use id_core::graph::live_sub_wire::{ClientFrame, HostFrame, Refusal, SubRegister};
use id_core::graph::query::{
    DisclosureProfile, GraphReadPolicy, Profile, Query, TermPattern, TriplePattern, Variable,
};
use id_core::graph::term::Term;
use id_core::signed_envelope::LogicalGraphId;
use proptest::prelude::*;

use id_store::graph_index::{
    AssertionKey, GraphIndex, IndexBatch, IndexDurability, IndexedTriple, Pattern,
};
use id_store::graph_live_feed::{
    AuthorizedSubscription, GraphIndexLiveAdapter, IndexMaskedMatrix, LiveFeedError,
    LiveSubAuthorizer,
};
use id_store::graph_live_sub::{BridgeError, GraphLiveSubBridge, TripleTerms, decode_row_triple};
use id_store::graph_query_ir::{GraphQueryIR, QueryError};

static NEXT_TMP_ID: AtomicU64 = AtomicU64::new(0);

struct SetPolicy {
    allowed: BTreeSet<[u8; 32]>,
    generation: u64,
    disclosure: DisclosureProfile,
}

impl GraphReadPolicy for SetPolicy {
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

struct TokenAuthorizer {
    scope: [u8; 32],
    allowed: BTreeSet<[u8; 32]>,
    generation: u64,
    max_rows: usize,
}

impl LiveSubAuthorizer for TokenAuthorizer {
    fn authorize(&self, _spec: &SubQuerySpec, cap_proof: &[u8]) -> Option<AuthorizedSubscription> {
        (cap_proof == b"valid-token").then(|| AuthorizedSubscription {
            scope: self.scope,
            policy: Box::new(SetPolicy {
                allowed: self.allowed.clone(),
                generation: self.generation,
                disclosure: DisclosureProfile::LowDisclosure,
            }),
            profile: Profile::INITIAL,
            max_rows: self.max_rows,
        })
    }
}

fn temp_redb_path(tag: &str) -> std::path::PathBuf {
    let seq = NEXT_TMP_ID.fetch_add(1, Ordering::Relaxed);
    std::env::temp_dir().join(format!(
        "id-store-xmod-live-{tag}-{}-{seq}.redb",
        std::process::id()
    ))
}

fn cbor_term(label: &str) -> Vec<u8> {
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
        subject: cbor_term(subj),
        predicate: cbor_term(pred),
        object: cbor_term(obj),
    }
}

fn drain_snapshot(
    bridge: &mut GraphLiveSubBridge,
    sub_id: u64,
) -> Result<BTreeSet<TripleTerms>, BridgeError> {
    let mut rows_out = BTreeSet::new();
    loop {
        match bridge.poll(sub_id)? {
            SubEvent::SnapshotPage {
                rows,
                complete,
                reset,
                ..
            } => {
                if reset {
                    rows_out.clear();
                }
                for row in rows {
                    rows_out.insert(decode_row_triple(&row)?);
                }
                if complete {
                    break;
                }
            }
            SubEvent::Delta { batch, .. } => {
                for op in &batch.ops {
                    if let DeltaOp::Insert { key, .. } = op {
                        let terms: TripleTerms =
                            postcard::from_bytes(key).map_err(|_| BridgeError::CorruptRow)?;
                        rows_out.insert(terms);
                    }
                }
                break;
            }
            SubEvent::GapReset { .. } | SubEvent::Terminated { .. } => break,
        }
    }
    Ok(rows_out)
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    #[test]
    fn prop_query_ir_and_live_sub_bridge_agree_on_seeded_rows(
        pairs in prop::collection::vec(("[a-z]{1,6}", "[a-z]{1,6}", any::<bool>()), 1..14),
        page_limit in 1usize..=5,
        policy_epoch in 1u64..100,
    ) {
        let g1 = [11u8; 32];
        let g2 = [22u8; 32];
        let path = temp_redb_path("seed");
        let index = GraphIndex::open(&path).unwrap();

        let mut triples = Vec::with_capacity(pairs.len());
        let mut expected_g1: BTreeSet<TripleTerms> = BTreeSet::new();
        for (i, (s, o, in_g1)) in pairs.iter().enumerate() {
            let g = if *in_g1 { g1 } else { g2 };
            let t = make_triple((i as u32) + 1, g, s, "rel", o);
            if *in_g1 {
                expected_g1.insert((t.graph, t.subject.clone(), t.predicate.clone(), t.object.clone()));
            }
            triples.push(t);
        }
        index.rebuild(triples).unwrap();

        let policy = SetPolicy {
            allowed: BTreeSet::from([g1]),
            generation: policy_epoch,
            disclosure: DisclosureProfile::LowDisclosure,
        };
        let ir = GraphQueryIR::new(Pattern {
            graph: g1,
            subject: None,
            predicate: Some(cbor_term("rel")),
            object: None,
        });

        let mut ir_rows: BTreeSet<TripleTerms> = BTreeSet::new();
        let mut cursor: Option<Vec<u8>> = None;
        loop {
            let page = ir.scan(&index, &policy, cursor.as_deref(), page_limit).unwrap();
            for row in page.rows {
                ir_rows.insert((row.graph, row.subject, row.predicate, row.object));
            }
            match page.next_cursor {
                Some(next) => cursor = Some(next),
                None => break,
            }
        }
        prop_assert_eq!(&ir_rows, &expected_g1);

        let mut bridge = GraphLiveSubBridge::new(HostConfig {
            store_epoch: 1,
            retention: 16,
            ring_cap: 16,
        });
        let sub_id = bridge
            .subscribe_pattern(&index, &policy, [7u8; 32], &ir, 16, None, page_limit)
            .unwrap();
        let live_rows = drain_snapshot(&mut bridge, sub_id).unwrap();
        prop_assert_eq!(&live_rows, &expected_g1);

        bridge.end(sub_id, EndReason::Cancelled).unwrap();
        drop(index);
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn prop_live_sub_bridge_disclosure_and_viskey_pattern_mismatch(
        subj_a in "[a-z]{1,6}",
        subj_b in "[a-z]{1,6}",
    ) {
        prop_assume!(subj_a != subj_b);
        let g1 = [31u8; 32];
        let g_secret = [32u8; 32];
        let path = temp_redb_path("disc");
        let index = GraphIndex::open(&path).unwrap();
        index
            .rebuild([make_triple(1, g_secret, &subj_a, "rel", "val")])
            .unwrap();

        let disclose_policy = SetPolicy {
            allowed: BTreeSet::from([g1]),
            generation: 1,
            disclosure: DisclosureProfile::DiscloseUnauthorized,
        };
        let low_policy = SetPolicy {
            allowed: BTreeSet::from([g1]),
            generation: 1,
            disclosure: DisclosureProfile::LowDisclosure,
        };
        let secret_ir = GraphQueryIR::new(Pattern {
            graph: g_secret,
            subject: None,
            predicate: None,
            object: None,
        });

        prop_assert!(matches!(
            secret_ir.scan(&index, &disclose_policy, None, 4),
            Err(QueryError::UnauthorizedGraph)
        ), "assertion failed");

        let mut bridge = GraphLiveSubBridge::new(HostConfig {
            store_epoch: 1,
            retention: 8,
            ring_cap: 8,
        });
        prop_assert!(matches!(
            bridge.subscribe_pattern(&index, &disclose_policy, [1u8; 32], &secret_ir, 4, None, 4),
            Err(BridgeError::UnauthorizedGraph)
        ), "assertion failed");

        let low_sub = bridge
            .subscribe_pattern(&index, &low_policy, [2u8; 32], &secret_ir, 4, None, 4)
            .unwrap();
        let leaked = drain_snapshot(&mut bridge, low_sub).unwrap();
        prop_assert!(leaked.is_empty(), "assertion failed");

        let pat_a = GraphQueryIR::new(Pattern {
            graph: g1,
            subject: Some(cbor_term(&subj_a)),
            predicate: None,
            object: None,
        });
        let pat_b = GraphQueryIR::new(Pattern {
            graph: g1,
            subject: Some(cbor_term(&subj_b)),
            predicate: None,
            object: None,
        });
        let _ = bridge
            .subscribe_pattern(&index, &low_policy, [3u8; 32], &pat_a, 4, None, 4)
            .unwrap();
        prop_assert!(matches!(
            bridge.subscribe_pattern(&index, &low_policy, [3u8; 32], &pat_b, 4, None, 4),
            Err(BridgeError::VisKeyPatternMismatch)
        ), "assertion failed");

        drop(index);
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn prop_live_feed_adapter_auth_refusal_and_masked_matrix_freshness(
        obj_initial in "[a-z]{1,6}",
        obj_added in "[a-z]{1,6}",
        epoch in 1u64..50,
    ) {
        prop_assume!(obj_initial != obj_added);
        let g1 = [41u8; 32];
        let g2 = [42u8; 32];
        let path = temp_redb_path("feed");
        let index = GraphIndex::open(&path).unwrap();
        index
            .rebuild([make_triple(1, g1, "alice", "likes", &obj_initial)])
            .unwrap();

        let mut adapter = GraphIndexLiveAdapter::new(HostConfig {
            store_epoch: 1,
            retention: 16,
            ring_cap: 8,
        });
        let sid = adapter.open_session();
        let auth = TokenAuthorizer {
            scope: [9u8; 32],
            allowed: BTreeSet::from([g1]),
            generation: epoch,
            max_rows: 64,
        };

        let s_var = Variable::new("s").unwrap();
        let o_var = Variable::new("o").unwrap();
        let query = Query {
            patterns: vec![TriplePattern {
                graph: None,
                subject: Some(TermPattern::Var(s_var)),
                predicate: Some(TermPattern::Exact(Term::typed(1, b"likes".to_vec()))),
                object: Some(TermPattern::Var(o_var.clone())),
            }],
            projection: vec![o_var],
            limit: None,
            cursor: None,
        };
        let qir = SubQuerySpec::new(query.clone()).encode().unwrap();

        // Unknown session refuses with UnknownSession.
        prop_assert!(matches!(
            adapter.handle_client_bytes(sid.wrapping_add(99), &index, &auth, b"bad"),
            Err(LiveFeedError::UnknownSession(_))
        ), "assertion failed");

        // Malformed bytes produce Refusal::Malformed.
        let malformed = adapter
            .handle_client_bytes(sid, &index, &auth, b"\xff\x00\xfe")
            .unwrap();
        prop_assert!(matches!(
            malformed.as_slice(),
            [HostFrame::Refused { refusal: Refusal::Malformed, .. }]
        ), "assertion failed");

        // Bad capability proof produces Refusal::Unavailable.
        let bad_cap = ClientFrame::Register(SubRegister {
            query_ir: qir.clone(),
            cap_proof: b"wrong-token".to_vec(),
            resume: None,
            initial_credits: 4,
            page_rows: 8,
        })
        .encode()
        .unwrap();
        let denied = adapter.handle_client_bytes(sid, &index, &auth, &bad_cap).unwrap();
        prop_assert!(matches!(
            denied.as_slice(),
            [HostFrame::Refused { refusal: Refusal::Unavailable, .. }]
        ), "assertion failed");

        // Valid registration seeds snapshot and reacts only to readable-graph commits.
        let good_reg = ClientFrame::Register(SubRegister {
            query_ir: qir,
            cap_proof: b"valid-token".to_vec(),
            resume: None,
            initial_credits: 8,
            page_rows: 16,
        })
        .encode()
        .unwrap();
        let frames = adapter.handle_client_bytes(sid, &index, &auth, &good_reg).unwrap();
        prop_assert!(frames.len() >= 2, "assertion failed");
        prop_assert!(matches!(frames[0], HostFrame::Registered { .. }), "assertion failed");

        let hidden_commit = index
            .commit_batch(
                IndexBatch {
                    triples: vec![make_triple(2, g2, "bob", "likes", &obj_added)],
                    ..IndexBatch::default()
                },
                IndexDurability::Immediate,
            )
            .unwrap();
        prop_assert!(adapter.on_index_commit(&index, &hidden_commit).unwrap().frames.is_empty(), "assertion failed");

        let visible_commit = index
            .commit_batch(
                IndexBatch {
                    triples: vec![make_triple(3, g1, "bob", "likes", &obj_added)],
                    ..IndexBatch::default()
                },
                IndexDurability::Immediate,
            )
            .unwrap();
        let dispatch = adapter.on_index_commit(&index, &visible_commit).unwrap();
        prop_assert!(!dispatch.frames.is_empty(), "assertion failed");

        let vis_key = QueryFeed::new(&[9u8; 32], query, 64).vis_key();
        let revoked = adapter.revoke_vis_key(&vis_key);
        prop_assert!(!revoked.is_empty(), "assertion failed");

        // IndexMaskedMatrix freshness checks policy epoch monotonicity.
        let p_now = SetPolicy {
            allowed: BTreeSet::from([g1]),
            generation: epoch,
            disclosure: DisclosureProfile::LowDisclosure,
        };
        let p_next = SetPolicy {
            allowed: BTreeSet::from([g1]),
            generation: epoch.saturating_add(1),
            disclosure: DisclosureProfile::LowDisclosure,
        };
        let mask = IndexMaskedMatrix::build(
            &index,
            &p_now,
            &VisibilityScope::new([LogicalGraphId::new(g1)]),
        )
        .unwrap();
        prop_assert!(mask.ensure_fresh(&index, &p_now).is_ok(), "assertion failed");
        prop_assert!(matches!(
            mask.ensure_fresh(&index, &p_next),
            Err(LiveFeedError::StaleMask)
        ), "assertion failed");

        prop_assert!(adapter.close_session(sid), "assertion failed");
        prop_assert!(!adapter.close_session(sid), "assertion failed");
        drop(index);
        let _ = std::fs::remove_file(path);
    }
}
