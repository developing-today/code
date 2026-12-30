//! Core (non-web) Super E2E integration tests across `id`, `id-core`, `id-store`,
//! and `id-worlds` (`M1` core foundation + deterministic PBT preview).
//!
//! Compiles and runs under both `--no-default-features` and `--all-features`.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

mod super_e2e_support;

use std::collections::BTreeSet;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use ed25519_dalek::SigningKey;
use id_core::admission_gate::{
    AdmissionContext, AdmissionGate, AdmissionReceipt, AdmissionRejection, GatePolicy,
    ScopeBindingAuthorizer, StaticSignerDirectory,
};
use id_core::content_id::raw_content_id;
use id_core::graph::accelerator::{
    AccelError, GraphAcceleratorPort, MaskedMatrix, ReferenceAccelerator, VisibilityScope,
};
use id_core::graph::blob_object::{
    BlobEncryptionProfile, BlobObjectV1, BlobResidencyScope, LogicalBlobId,
};
use id_core::graph::datalog::{
    Arg, DatalogLimits, Literal, Program, Rule, evaluate as eval_datalog,
};
use id_core::graph::live_query::{QueryFeed, decode_row_key};
use id_core::graph::live_sub::{
    DeltaOp, GapReason, HostConfig, LiveSubHost, Registration, SubEvent,
};
use id_core::graph::query::{
    DisclosureProfile, GraphReadPolicy, Profile, Query, Snapshot, StoredAssertion, TermPattern,
    TriplePattern, Variable,
};
use id_core::graph::term::{Term as GraphTerm, Triple};
use id_core::id_shape::{ContentId, HashProfile};
use id_core::portable_graph::cid;
use id_core::signed_envelope::{
    Body, Envelope, EnvelopeId, LogicalGraphId, PayloadId, SUITE_ED25519,
};
use id_store::admission::{
    AdmissionPipeline, FileOperationLedger, FileOutboxJournal, OperationId, Reauthorizer,
};
use id_store::blob_object_store::{BlobObjectStore, PutOutcome};
use id_store::graph_index::{AssertionKey, GraphIndex, IndexedTriple, Pattern};
use id_store::graph_live_sub::{GraphLiveSubBridge, decode_row_triple};
use id_store::graph_query_ir::{Clause, GraphQueryIR, JoinQuery, QueryError, Term as IrTerm};
use id_worlds::world::JournalEntry;
use id_worlds::world_store::{
    FileJournal, WORLD_JOURNAL_DOMAIN, WorldJournalAdmission, WorldJournalAdmissionOutcome,
};
use proptest::prelude::*;
use serde_json::{Value, json};
use tempfile::TempDir;

use super_e2e_support::{OracleId, OracleTracker, run_id_cli};

#[derive(Debug)]
struct StaticPolicy {
    readable: BTreeSet<[u8; 32]>,
    epoch: AtomicU64,
    disclosure: DisclosureProfile,
}

impl StaticPolicy {
    fn new(graphs: &[u8], epoch: u64, disclosure: DisclosureProfile) -> Self {
        Self {
            readable: graphs.iter().map(|g| [*g; 32]).collect(),
            epoch: AtomicU64::new(epoch),
            disclosure,
        }
    }
}

impl GraphReadPolicy for StaticPolicy {
    fn may_read(&self, graph: &LogicalGraphId) -> bool {
        self.readable.contains(graph.as_bytes())
    }

    fn authority_generation(&self) -> u64 {
        self.epoch.load(Ordering::SeqCst)
    }

    fn disclosure_profile(&self) -> DisclosureProfile {
        self.disclosure
    }
}

fn test_graph_term(s: &str) -> GraphTerm {
    GraphTerm::typed(1, s.as_bytes().to_vec())
}

fn make_indexed_triple(graph: u8, rec: u8, idx: u32, s: &str, p: &str, o: &str) -> IndexedTriple {
    IndexedTriple {
        key: AssertionKey {
            record: [rec; 32],
            index: idx,
        },
        graph: [graph; 32],
        subject: s.as_bytes().to_vec(),
        predicate: p.as_bytes().to_vec(),
        object: o.as_bytes().to_vec(),
    }
}

fn make_stored_assertion(g: u8, idx: u32, s: &str, p: &str, o: &str) -> StoredAssertion {
    StoredAssertion {
        record: EnvelopeId::from_content_id(
            ContentId::of_bytes(
                HashProfile::RawBlake3_256,
                &[&[g][..], &idx.to_be_bytes()].concat(),
            )
            .unwrap(),
        ),
        index: idx,
        graph: LogicalGraphId::new([g; 32]),
        triple: Triple::new(test_graph_term(s), test_graph_term(p), test_graph_term(o)),
        source_record: None,
    }
}

/// Oracle (`ORA-BAO-STREAM`): real `id put` / `id get` / `id graph add` / `id graph get`
/// preserve exact multi-chunk bytes and produce canonical `raw-blake3-256` digests.
/// Child peak RSS ceiling verification belongs to Wave 2 `super_e2e_scale_latency` using real `VmHWM`/`wait4`.
#[test]
fn cli_multi_chunk_put_get_and_graph_add_ora_bao_stream() {
    let mut tracker = OracleTracker::new("T1-A2-04-CORE-CLI", OracleId::OraBaoStream);
    let tmp = TempDir::new().unwrap();
    let data_dir = tmp.path().join("node-data");
    let graph_dir = tmp.path().join("graph-store");
    std::fs::create_dir_all(&data_dir).unwrap();

    // 512 KiB multi-chunk payload (32 Bao 16KiB chunk groups)
    let payload: Vec<u8> = (0..(512 * 1024))
        .map(|i| u8::try_from((i * 31 + 7) % 251).unwrap())
        .collect();
    let src_file = tmp.path().join("multi_chunk.bin");
    std::fs::write(&src_file, &payload).unwrap();
    let expected_cid = cid(&payload);
    tracker.assert_content_id(&payload, &expected_cid);
    let put = run_id_cli(
        tmp.path(),
        &[
            "--data-dir",
            data_dir.to_str().unwrap(),
            "put",
            &format!("{}:multi.bin", src_file.display()),
        ],
        None,
    );
    assert_eq!(put.exit_code, 0, "id put failed: {}", put.stderr);
    tracker.record_assertion();

    let out_file = tmp.path().join("recovered.bin");
    let get = run_id_cli(
        &data_dir,
        &[
            "--data-dir",
            data_dir.to_str().unwrap(),
            "get",
            &format!("multi.bin:{}", out_file.display()),
        ],
        None,
    );
    assert_eq!(get.exit_code, 0, "id get failed: {}", get.stderr);
    assert_eq!(std::fs::read(&out_file).unwrap(), payload);
    tracker.record_assertion();

    let g_add = run_id_cli(
        tmp.path(),
        &[
            "graph",
            "--store",
            graph_dir.to_str().unwrap(),
            "--inline",
            "0",
            "add",
            src_file.to_str().unwrap(),
            "--label",
            "chunked.bin",
        ],
        None,
    );
    assert_eq!(g_add.exit_code, 0, "id graph add failed: {}", g_add.stderr);
    let desc_id = g_add.stdout.trim();
    assert!(desc_id.starts_with("content/raw-blake3-256."));
    let g_out = tmp.path().join("graph_recovered.bin");
    let g_get = run_id_cli(
        tmp.path(),
        &[
            "graph",
            "--store",
            graph_dir.to_str().unwrap(),
            "get",
            desc_id,
            g_out.to_str().unwrap(),
        ],
        None,
    );
    assert_eq!(g_get.exit_code, 0, "id graph get failed: {}", g_get.stderr);
    assert_eq!(std::fs::read(&g_out).unwrap(), payload);
    tracker.record_assertion();
    tracker.finish();
}

/// Oracle (`ORA-BAO-STREAM`): `BlobObjectV1` + `BlobObjectStore` verify exact BLAKE3 digests,
/// deduplicate identical payload bytes, and reject tampered bytes fail-closed.
#[test]
fn blob_object_store_dedup_and_tamper_rejection_ora_bao_stream() {
    let mut tracker = OracleTracker::new("T1-A2-04-BLOB-OBJ", OracleId::OraBaoStream);
    let tmp = TempDir::new().unwrap();
    let store = BlobObjectStore::open(tmp.path().join("blobs.redb")).unwrap();
    let key = SigningKey::from_bytes(&[9_u8; 32]);
    let payload = b"immutable-bao-object-payload-bytes".repeat(2048);
    let content_id = raw_content_id(&payload);
    tracker.assert_content_id(&payload, &content_id.to_string());

    let meta = BlobObjectV1 {
        logical_id: LogicalBlobId::new([3_u8; 32]),
        content_id,
        bao_chunk_log: 4,
        byte_len: u64::try_from(payload.len()).unwrap(),
        media_type: "application/octet-stream".to_owned(),
        encryption: BlobEncryptionProfile::Plaintext,
        residency_scope: BlobResidencyScope::Unscoped,
        metadata: None,
    };
    let opened = meta
        .sign(LogicalGraphId::new([1_u8; 32]), "e2e", "alice", &key)
        .unwrap();

    // Tampered payload rejected BEFORE persistence
    let mut bad_payload = payload.clone();
    bad_payload[17] ^= 0x01;
    assert!(store.put_with_bytes(&opened, &bad_payload).is_err());
    assert!(store.get_object(&opened.id).unwrap().is_none());
    tracker.record_assertion();

    // Valid put succeeds and second distinct metadata with same bytes deduplicates payload
    let first = store.put_with_bytes(&opened, &payload).unwrap();
    assert_eq!(first.metadata, PutOutcome::Inserted);
    assert!(first.newly_stored_bytes);

    let meta2 = BlobObjectV1 {
        logical_id: LogicalBlobId::new([4_u8; 32]),
        ..meta
    };
    let opened2 = meta2
        .sign(LogicalGraphId::new([1_u8; 32]), "e2e", "alice", &key)
        .unwrap();
    let second = store.put_with_bytes(&opened2, &payload).unwrap();
    assert_eq!(second.metadata, PutOutcome::Inserted);
    assert!(!second.newly_stored_bytes);
    assert_eq!(
        store.get_verified_bytes(&content_id).unwrap().unwrap(),
        payload
    );
    tracker.record_assertion();
    tracker.finish();
}

/// Oracle (`ORA-GRAPH-QUERY`): `GraphIndex` + `GraphQueryIR` + `JoinQuery` + `KeysetCursorV2`
/// paginate identically to full scan, enforce `LowDisclosure` zero-cost denial, and fail closed
/// on authority epoch bump.
#[test]
fn graph_index_join_cursor_and_disclosure_ora_graph_query() {
    let mut tracker = OracleTracker::new("T1-A2-06-GRAPH-IR", OracleId::OraGraphQuery);
    let tmp = TempDir::new().unwrap();
    let idx = GraphIndex::open(tmp.path().join("idx.redb")).unwrap();
    idx.rebuild([
        make_indexed_triple(1, 1, 0, "alice", "knows", "bob"),
        make_indexed_triple(1, 2, 0, "alice", "knows", "carol"),
        make_indexed_triple(1, 3, 0, "bob", "likes", "rust"),
        make_indexed_triple(1, 4, 0, "carol", "likes", "wasm"),
        make_indexed_triple(2, 5, 0, "secret", "likes", "hidden"),
    ])
    .unwrap();

    let policy_g1 = StaticPolicy::new(&[1], 10, DisclosureProfile::LowDisclosure);
    let scan_ir = GraphQueryIR::new(Pattern {
        graph: [1; 32],
        subject: Some(b"alice".to_vec()),
        predicate: None,
        object: None,
    });
    let p1 = scan_ir.scan(&idx, &policy_g1, None, 1).unwrap();
    let c1 = p1.next_cursor.clone().unwrap();
    let p2 = scan_ir.scan(&idx, &policy_g1, Some(&c1), 1).unwrap();
    assert!(p2.next_cursor.is_none());
    let paged: Vec<_> = p1.rows.into_iter().chain(p2.rows).collect();
    let full = scan_ir.scan(&idx, &policy_g1, None, 10).unwrap().rows;
    assert_eq!(paged, full);
    let alice_objects: BTreeSet<Vec<u8>> = paged.iter().map(|r| r.object.clone()).collect();
    assert_eq!(
        alice_objects,
        BTreeSet::from([b"bob".to_vec(), b"carol".to_vec()])
    );
    tracker.record_assertion();

    // Epoch bump rejects cached cursor fail-closed
    let policy_g1_epoch11 = StaticPolicy::new(&[1], 11, DisclosureProfile::LowDisclosure);
    let stale_res = scan_ir.scan(&idx, &policy_g1_epoch11, Some(&c1), 1);
    tracker.assert_cursor_rejected(&stale_res, "CursorExpired", "policy epoch bump");

    // LowDisclosure on unreadable graph 2 returns empty zero-cost page (no leak)
    let denied_ir = GraphQueryIR::new(Pattern {
        graph: [2; 32],
        subject: None,
        predicate: None,
        object: None,
    });
    let denied_page = denied_ir.scan(&idx, &policy_g1, None, 10).unwrap();
    assert!(denied_page.rows.is_empty());
    assert_eq!(denied_page.cost.scanned_rows, 0);

    // DiscloseUnauthorized on unreadable graph 2 refuses explicitly with UnauthorizedGraph
    let policy_disclose = StaticPolicy::new(&[1], 10, DisclosureProfile::DiscloseUnauthorized);
    let unauth_res = denied_ir.scan(&idx, &policy_disclose, None, 10);
    tracker.assert_cursor_rejected(&unauth_res, "UnauthorizedGraph", "unreadable graph scan");
    tracker.record_assertion();

    // Multi-pattern JoinQuery over graph 1
    let join = JoinQuery::new(vec![
        Clause {
            graph: [1; 32],
            subject: IrTerm::Const(b"alice".to_vec()),
            predicate: IrTerm::Const(b"knows".to_vec()),
            object: IrTerm::Var("friend".to_owned()),
        },
        Clause {
            graph: [1; 32],
            subject: IrTerm::Var("friend".to_owned()),
            predicate: IrTerm::Const(b"likes".to_vec()),
            object: IrTerm::Var("topic".to_owned()),
        },
    ]);
    let jp1 = join.execute(&idx, &policy_g1, None, 1).unwrap();
    let jc = jp1.next_cursor.clone().unwrap();
    let jp2 = join.execute(&idx, &policy_g1, Some(&jc), 1).unwrap();
    assert!(jp2.next_cursor.is_none());
    let topics: BTreeSet<Vec<u8>> = jp1
        .rows
        .into_iter()
        .chain(jp2.rows)
        .map(|b| b["topic"].clone())
        .collect();
    assert_eq!(topics, BTreeSet::from([b"rust".to_vec(), b"wasm".to_vec()]));

    // JoinQuery touching unreadable graph 2 under LowDisclosure returns empty zero-cost page
    let denied_join = JoinQuery::new(vec![Clause {
        graph: [2; 32],
        subject: IrTerm::Var("s".to_owned()),
        predicate: IrTerm::Const(b"likes".to_vec()),
        object: IrTerm::Var("o".to_owned()),
    }]);
    let dj = denied_join.execute(&idx, &policy_g1, None, 10).unwrap();
    assert!(dj.rows.is_empty());
    assert_eq!(dj.cost.scanned_rows, 0);
    tracker.record_assertion();
    tracker.finish();
}

/// Oracle (`ORA-GRAPH-QUERY`): `GraphLiveSubBridge` and `QueryFeed` propagate incremental
/// inserts, withdrawals, and policy-epoch gap resets with exact decoded row payloads.
#[test]
fn graph_live_sub_bridge_and_query_feed_ora_graph_query() {
    let mut tracker = OracleTracker::new("T1-A2-06-LIVE-SUB", OracleId::OraGraphQuery);
    let tmp = TempDir::new().unwrap();
    let idx = GraphIndex::open(tmp.path().join("live_idx.redb")).unwrap();
    let t1 = make_indexed_triple(1, 1, 0, "ada", "status", "online");
    idx.rebuild([t1.clone()]).unwrap();

    let policy = StaticPolicy::new(&[1], 1, DisclosureProfile::DiscloseUnauthorized);
    let mut bridge = GraphLiveSubBridge::new(HostConfig {
        store_epoch: 1,
        retention: 16,
        ring_cap: 16,
    });
    let vis_key = [7_u8; 32];
    let ir = GraphQueryIR::new(Pattern {
        graph: [1; 32],
        subject: None,
        predicate: Some(b"status".to_vec()),
        object: None,
    });
    let sub_id = bridge
        .subscribe_pattern(&idx, &policy, vis_key, &ir, 8, None, 10)
        .unwrap();
    match bridge.poll(sub_id).unwrap() {
        SubEvent::SnapshotPage {
            rows,
            complete: true,
            ..
        } => {
            assert_eq!(rows.len(), 1);
            let decoded = decode_row_triple(&rows[0]).unwrap();
            assert_eq!(
                decoded,
                (
                    [1; 32],
                    b"ada".to_vec(),
                    b"status".to_vec(),
                    b"online".to_vec()
                )
            );
        }
        other => panic!("expected complete SnapshotPage, got {other:?}"),
    }
    tracker.record_assertion();

    let t2 = make_indexed_triple(1, 2, 0, "grace", "status", "ready");
    bridge.apply_mutations(vis_key, &[t2], &[]).unwrap();
    match bridge.poll(sub_id).unwrap() {
        SubEvent::Delta { batch, .. } => {
            assert_eq!(batch.ops.len(), 1);
            match &batch.ops[0] {
                DeltaOp::Insert { key, .. } => {
                    let decoded: ([u8; 32], Vec<u8>, Vec<u8>, Vec<u8>) =
                        postcard::from_bytes(key).unwrap();
                    assert_eq!(
                        decoded,
                        (
                            [1; 32],
                            b"grace".to_vec(),
                            b"status".to_vec(),
                            b"ready".to_vec()
                        )
                    );
                }
                other => panic!("expected DeltaOp::Insert, got {other:?}"),
            }
        }
        other => panic!("expected Delta, got {other:?}"),
    }
    bridge.apply_mutations(vis_key, &[], &[t1]).unwrap();
    match bridge.poll(sub_id).unwrap() {
        SubEvent::Delta { batch, .. } => {
            assert_eq!(batch.ops.len(), 1);
            match &batch.ops[0] {
                DeltaOp::Retract { key, .. } => {
                    let decoded: ([u8; 32], Vec<u8>, Vec<u8>, Vec<u8>) =
                        postcard::from_bytes(key).unwrap();
                    assert_eq!(
                        decoded,
                        (
                            [1; 32],
                            b"ada".to_vec(),
                            b"status".to_vec(),
                            b"online".to_vec()
                        )
                    );
                }
                other => panic!("expected DeltaOp::Retract, got {other:?}"),
            }
        }
        other => panic!("expected retract Delta, got {other:?}"),
    }
    bridge.bump_policy_epoch(&vis_key);
    assert!(matches!(
        bridge.poll(sub_id).unwrap(),
        SubEvent::GapReset {
            reason: GapReason::PolicyEpoch
        }
    ));
    tracker.record_assertion();

    // QueryFeed differential check against Snapshot
    let q = Query {
        patterns: vec![TriplePattern {
            graph: Some(LogicalGraphId::new([1; 32])),
            subject: Some(TermPattern::Var(Variable::new("s").unwrap())),
            predicate: Some(TermPattern::Exact(test_graph_term("likes"))),
            object: Some(TermPattern::Var(Variable::new("o").unwrap())),
        }],
        projection: vec![Variable::new("o").unwrap()],
        limit: None,
        cursor: None,
    };
    let mut host = LiveSubHost::new(HostConfig {
        store_epoch: 1,
        retention: 16,
        ring_cap: 16,
    });
    let mut feed = QueryFeed::new(&[5_u8; 32], q, 100);
    let _fsub = host
        .register(Registration {
            vis_key: feed.vis_key(),
            initial_credits: 16,
            resume: None,
            page_rows: 100,
        })
        .unwrap();
    let s1 = Snapshot::new(vec![
        make_stored_assertion(1, 1, "ada", "likes", "id"),
        make_stored_assertion(1, 2, "bob", "likes", "id"),
    ]);
    let o1 = feed
        .refresh(&s1, &policy, &Profile::INITIAL, &mut host)
        .unwrap();
    assert_eq!(o1.asserted, 2);
    let s2 = Snapshot::new(vec![make_stored_assertion(1, 1, "ada", "likes", "id")]);
    let o2 = feed
        .refresh(&s2, &policy, &Profile::INITIAL, &mut host)
        .unwrap();
    assert_eq!(o2.withdrawn, 1);
    let surviving = feed.rows();
    assert_eq!(surviving.len(), 1);
    assert_eq!(surviving[0].1, 1);
    assert_eq!(
        decode_row_key(&surviving[0].0).unwrap(),
        vec![test_graph_term("id")]
    );
    tracker.record_assertion();
    tracker.finish();
}

/// Oracle (`ORA-PORT-CAP`): Stratified Datalog recursion/negation and pre-algorithm
/// `MaskedMatrix` + `ReferenceAccelerator` enforce graph caps and fail closed on stale epochs.
#[test]
fn datalog_and_masked_accelerator_ora_port_cap() {
    let mut tracker = OracleTracker::new("T1-A2-06-DATALOG-ACCEL", OracleId::OraPortCap);
    let policy = StaticPolicy::new(&[1], 3, DisclosureProfile::DiscloseUnauthorized);
    let snap = Snapshot::new(vec![
        make_stored_assertion(1, 1, "a", "parent", "b"),
        make_stored_assertion(1, 2, "b", "parent", "c"),
        make_stored_assertion(2, 3, "b", "parent", "secret"),
    ]);

    let v = |n: &str| Arg::Var(Variable::new(n).unwrap());
    let prog = Program {
        rules: vec![
            Rule {
                head_predicate: test_graph_term("anc"),
                head_subject: v("X"),
                head_object: v("Y"),
                body: vec![Literal {
                    predicate: test_graph_term("parent"),
                    subject: v("X"),
                    object: v("Y"),
                    negated: false,
                }],
            },
            Rule {
                head_predicate: test_graph_term("anc"),
                head_subject: v("X"),
                head_object: v("Y"),
                body: vec![
                    Literal {
                        predicate: test_graph_term("parent"),
                        subject: v("X"),
                        object: v("Z"),
                        negated: false,
                    },
                    Literal {
                        predicate: test_graph_term("anc"),
                        subject: v("Z"),
                        object: v("Y"),
                        negated: false,
                    },
                ],
            },
        ],
    };
    let eval = eval_datalog(&prog, &snap, &policy, &DatalogLimits::INITIAL).unwrap();
    let derived_set: BTreeSet<(Vec<u8>, Vec<u8>, Vec<u8>)> = eval
        .derived
        .iter()
        .map(|d| {
            (
                d.predicate.to_bytes().unwrap(),
                d.subject.to_bytes().unwrap(),
                d.object.to_bytes().unwrap(),
            )
        })
        .collect();
    let enc = |s: &str| test_graph_term(s).to_bytes().unwrap();
    assert_eq!(eval.derived.len(), 3);
    assert_eq!(
        derived_set,
        BTreeSet::from([
            (enc("anc"), enc("a"), enc("b")),
            (enc("anc"), enc("a"), enc("c")),
            (enc("anc"), enc("b"), enc("c")),
        ])
    );

    // Stratified negation check: unblocked(X, Y) :- parent(X, Y), not blocked(X, Y).
    let neg_snap = Snapshot::new(vec![
        make_stored_assertion(1, 1, "a", "parent", "b"),
        make_stored_assertion(1, 2, "b", "parent", "c"),
        make_stored_assertion(1, 3, "a", "blocked", "b"),
    ]);
    let neg_prog = Program {
        rules: vec![Rule {
            head_predicate: test_graph_term("unblocked"),
            head_subject: v("X"),
            head_object: v("Y"),
            body: vec![
                Literal {
                    predicate: test_graph_term("parent"),
                    subject: v("X"),
                    object: v("Y"),
                    negated: false,
                },
                Literal {
                    predicate: test_graph_term("blocked"),
                    subject: v("X"),
                    object: v("Y"),
                    negated: true,
                },
            ],
        }],
    };
    let neg_eval = eval_datalog(&neg_prog, &neg_snap, &policy, &DatalogLimits::INITIAL).unwrap();
    let neg_set: BTreeSet<(Vec<u8>, Vec<u8>, Vec<u8>)> = neg_eval
        .derived
        .iter()
        .map(|d| {
            (
                d.predicate.to_bytes().unwrap(),
                d.subject.to_bytes().unwrap(),
                d.object.to_bytes().unwrap(),
            )
        })
        .collect();
    assert_eq!(neg_eval.derived.len(), 1);
    assert_eq!(
        neg_set,
        BTreeSet::from([(enc("unblocked"), enc("b"), enc("c"))])
    );
    tracker.record_assertion();

    let scope = VisibilityScope::new([LogicalGraphId::new([1; 32]), LogicalGraphId::new([2; 32])]);
    let matrix = MaskedMatrix::build(&snap, &policy, &scope);
    let port = ReferenceAccelerator;
    let reached = port
        .reachable(&matrix, &snap, &policy, &test_graph_term("a"), 10)
        .unwrap();
    assert_eq!(
        reached,
        vec![
            test_graph_term("a"),
            test_graph_term("b"),
            test_graph_term("c")
        ]
    );
    policy.epoch.store(4, Ordering::SeqCst);
    assert_eq!(
        port.degrees(&matrix, &snap, &policy).unwrap_err(),
        AccelError::StaleMask
    );
    tracker.record_assertion();
    tracker.finish();
}

/// Oracle (`ORA-WORLD-AUTH`): `FileJournal` + `WorldJournalAdmission` persists signed world
/// entries cleanly and prevents duplicate replay across reopen.
#[test]
fn file_journal_admission_replay_idempotency_ora_world_auth() {
    struct EpochReauth(u64);
    impl Reauthorizer for EpochReauth {
        fn policy_epoch(&self) -> u64 {
            self.0
        }
        fn reauthorize(
            &self,
            _receipt: &AdmissionReceipt,
            _context: &AdmissionContext,
        ) -> Result<(), AdmissionRejection> {
            Ok(())
        }
    }

    let mut tracker = OracleTracker::new("T1-A2-02-JOURNAL", OracleId::OraWorldAuth);
    let tmp = TempDir::new().unwrap();
    let jpath = tmp.path().join("world.jsonl");
    let ldir = tmp.path().join("ledger");
    let odir = tmp.path().join("outbox");
    let sk = SigningKey::from_bytes(&[19_u8; 32]);
    let mut dir = StaticSignerDirectory::new();
    dir.register("alice", sk.verifying_key().to_bytes());

    let payload = serde_json::to_vec(&JournalEntry::Revoked {
        participant_id: 7,
        by: None,
        revoked_at: None,
    })
    .unwrap();
    let env = Envelope::sign(
        Body {
            domain: WORLD_JOURNAL_DOMAIN.to_owned(),
            context: "e2e-tenant".to_owned(),
            subject: None,
            graph: None,
            predecessor: None,
            signer_id: "alice".to_owned(),
            key: sk.verifying_key().to_bytes(),
            suite: SUITE_ED25519.to_owned(),
            payload_id: PayloadId::of(HashProfile::RawBlake3_256, &payload).unwrap(),
            payload_length: u64::try_from(payload.len()).unwrap(),
        },
        payload,
        &sk,
    )
    .unwrap();

    let mk_adm = || {
        let gate = AdmissionGate::new(
            GatePolicy::admitting([WORLD_JOURNAL_DOMAIN.to_owned()]),
            dir.clone(),
            ScopeBindingAuthorizer,
        );
        WorldJournalAdmission::new(AdmissionPipeline::new(
            gate,
            Arc::new(EpochReauth(1)),
            Arc::new(FileOperationLedger::new(&ldir)),
            Arc::new(FileOutboxJournal::new(&odir)),
        ))
    };

    let ctx = AdmissionContext::new("alice", "e2e-tenant", "admission:write").unwrap();
    {
        let (mut j, _) = FileJournal::open(&jpath, "super-e2e-world").unwrap();
        let res = mk_adm()
            .admit_append(&mut j, OperationId::new("op-1").unwrap(), &env, &ctx)
            .unwrap();
        assert!(matches!(
            res,
            WorldJournalAdmissionOutcome::Committed { .. }
        ));
    }
    let (mut j2, entries1) = FileJournal::open(&jpath, "super-e2e-world").unwrap();
    let replay = mk_adm()
        .admit_append(&mut j2, OperationId::new("op-1").unwrap(), &env, &ctx)
        .unwrap();
    assert!(matches!(
        replay,
        WorldJournalAdmissionOutcome::AlreadyCommitted { .. }
    ));
    drop(j2);
    let (_, entries2) = FileJournal::open(&jpath, "super-e2e-world").unwrap();
    assert_eq!(
        entries1.len(),
        2,
        "journal must contain Created header + 1 admitted entry"
    );
    assert_eq!(entries2, entries1);
    assert!(matches!(
        &entries1[0],
        JournalEntry::Created { world_id, .. } if world_id == "super-e2e-world"
    ));
    assert!(matches!(
        entries1[1],
        JournalEntry::Revoked {
            participant_id: 7,
            ..
        }
    ));
    tracker.record_assertion();
    tracker.finish();
}

/// Oracle (`ORA-GRAPH-QUERY`): Real `id graph eval` / `apply` / `match` / `share` / `unpack`
/// matches independent expectations and rejects tampered packs.
#[test]
fn cli_portable_graph_eval_apply_and_tamper_pack_ora_graph_query() {
    let mut tracker = OracleTracker::new("T1-A2-03-CLI-GRAPH", OracleId::OraGraphQuery);
    let tmp = TempDir::new().unwrap();
    let store = tmp.path().join("g1");
    let clean = tmp.path().join("g2");
    let plan = json!({
        "operations": [
            {"op": "node", "namespace": "e2e", "name": "Alice"},
            {"op": "node", "namespace": "e2e", "name": "Bob"},
            {"op": "link", "from": "$0", "to": "$1", "relation": "mentors"},
            {"op": "property", "subject": "$2", "key": "weight", "value": 42}
        ]
    });
    let eval_req = json!({
        "operations": plan["operations"],
        "pattern": "MATCH (a)-[e:mentors]->(b) WHERE e.weight=42 RETURN a.label AS src, b.label AS dst"
    });
    let eval_out = run_id_cli(
        tmp.path(),
        &["graph", "eval"],
        Some(eval_req.to_string().as_bytes()),
    );
    assert_eq!(eval_out.exit_code, 0, "eval failed: {}", eval_out.stderr);
    let eval_json: Value = serde_json::from_str(&eval_out.stdout).unwrap();
    assert_eq!(eval_json["rows"], json!([{"src": "Alice", "dst": "Bob"}]));
    tracker.record_assertion();

    let apply_out = run_id_cli(
        tmp.path(),
        &["graph", "--store", store.to_str().unwrap(), "apply"],
        Some(plan.to_string().as_bytes()),
    );
    assert_eq!(apply_out.exit_code, 0, "apply failed: {}", apply_out.stderr);
    let match_q =
        "MATCH (a)-[e:mentors]->(b) WHERE e.weight=42 RETURN a.label AS src, b.label AS dst";
    let match_out = run_id_cli(
        tmp.path(),
        &[
            "graph",
            "--store",
            store.to_str().unwrap(),
            "match",
            match_q,
        ],
        None,
    );
    assert_eq!(match_out.exit_code, 0, "match failed: {}", match_out.stderr);
    assert_eq!(
        serde_json::from_str::<Value>(&match_out.stdout).unwrap(),
        json!([{"src": "Alice", "dst": "Bob"}])
    );

    let pack_path = tmp.path().join("export.idpack");
    let share_out = run_id_cli(
        tmp.path(),
        &[
            "graph",
            "--store",
            store.to_str().unwrap(),
            "share",
            "--match",
            "MATCH (a)-[e:mentors]->(b) RETURN a,e,b",
            "--properties",
            "--pack",
            pack_path.to_str().unwrap(),
            "--full",
        ],
        None,
    );
    assert_eq!(share_out.exit_code, 0, "share failed: {}", share_out.stderr);

    // Valid pack MUST unpack cleanly and answer the same query BEFORE testing tampered rejection.
    let clean_ok = tmp.path().join("g2_ok");
    let unpack_ok = run_id_cli(
        tmp.path(),
        &[
            "graph",
            "--store",
            clean_ok.to_str().unwrap(),
            "unpack",
            pack_path.to_str().unwrap(),
        ],
        None,
    );
    assert_eq!(
        unpack_ok.exit_code, 0,
        "valid unpack failed: {}",
        unpack_ok.stderr
    );
    let ok_match = run_id_cli(
        tmp.path(),
        &[
            "graph",
            "--store",
            clean_ok.to_str().unwrap(),
            "match",
            match_q,
        ],
        None,
    );
    assert_eq!(
        ok_match.exit_code, 0,
        "post-unpack match failed: {}",
        ok_match.stderr
    );
    assert_eq!(
        serde_json::from_str::<Value>(&ok_match.stdout).unwrap(),
        json!([{"src": "Alice", "dst": "Bob"}])
    );

    let mut bytes = std::fs::read(&pack_path).unwrap();
    *bytes.last_mut().unwrap() ^= 0xff;
    let bad_pack = tmp.path().join("tampered.idpack");
    std::fs::write(&bad_pack, bytes).unwrap();
    let unpack_bad = run_id_cli(
        tmp.path(),
        &[
            "graph",
            "--store",
            clean.to_str().unwrap(),
            "unpack",
            bad_pack.to_str().unwrap(),
        ],
        None,
    );
    assert_ne!(unpack_bad.exit_code, 0, "tampered idpack MUST be rejected");
    tracker.record_assertion();
    tracker.finish();
}

proptest! {
    #![proptest_config(ProptestConfig {
        failure_persistence: None,
        cases: 32,
        ..ProptestConfig::default()
    })]

    /// Property (`PBT-02` / `PBT-04` preview): `KeysetCursorV2` page concatenation equals
    /// full scan and the exact expected object set, epoch increments refuse resume, and
    /// 1-bit corruption at any payload offset fails BLAKE3.
    #[test]
    fn pbt_keyset_cursor_pagination_and_bao_tamper_invariants(
        count in 0usize..12,
        page_size in 1usize..5,
        payload_len in 64usize..4096,
        flip_idx in any::<usize>(),
    ) {
        let tmp = TempDir::new().unwrap();
        let idx = GraphIndex::open(tmp.path().join("pbt_idx.redb")).unwrap();
        let rows: Vec<_> = (0..count)
            .map(|i| make_indexed_triple(1, u8::try_from(i + 1).unwrap(), 0, "s", "p", &format!("v{i:02}")))
            .collect();
        let expected_objs: BTreeSet<Vec<u8>> = (0..count)
            .map(|i| format!("v{i:02}").into_bytes())
            .collect();
        idx.rebuild(rows).unwrap();
        let policy = StaticPolicy::new(&[1], 1, DisclosureProfile::DiscloseUnauthorized);
        let ir = GraphQueryIR::new(Pattern {
            graph: [1; 32],
            subject: None,
            predicate: None,
            object: None,
        });
        let full = ir.scan(&idx, &policy, None, 100).unwrap().rows;
        let mut combined = Vec::new();
        let mut cursor: Option<Vec<u8>> = None;
        let mut first_cursor: Option<Vec<u8>> = None;
        let max_iters = count + 4;
        let mut iters = 0usize;
        loop {
            iters += 1;
            prop_assert!(
                iters <= max_iters,
                "cursor pagination exceeded iteration cap ({iters} > {max_iters})"
            );
            let page = ir.scan(&idx, &policy, cursor.as_deref(), page_size).unwrap();
            if first_cursor.is_none() {
                first_cursor.clone_from(&page.next_cursor);
            }
            combined.extend(page.rows);
            match page.next_cursor {
                Some(c) => cursor = Some(c),
                None => break,
            }
        }
        prop_assert_eq!(combined.len(), count);
        let got_objs: BTreeSet<Vec<u8>> = combined.iter().map(|r| r.object.clone()).collect();
        prop_assert_eq!(got_objs, expected_objs);
        prop_assert_eq!(combined, full);

        let mut cursor_rejected = false;
        if let Some(c) = first_cursor {
            let bumped = StaticPolicy::new(&[1], 2, DisclosureProfile::DiscloseUnauthorized);
            let err = ir.scan(&idx, &bumped, Some(&c), page_size);
            prop_assert!(matches!(err, Err(QueryError::CursorExpired)));
            cursor_rejected = true;
        }

        let bytes: Vec<u8> = (0..payload_len).map(|i| u8::try_from(i % 251).unwrap()).collect();
        let expected_cid = raw_content_id(&bytes);
        let mut bad = bytes;
        bad[flip_idx % payload_len] ^= 0x01;
        prop_assert_ne!(raw_content_id(&bad), expected_cid);

        // Record anti-vacuity tracker only after prop_assert! checks so proptest shrink returns
        // do not trigger OracleTracker::drop panics and mask the real counterexample.
        let mut tracker = OracleTracker::new("PBT-M1-CURSOR-BAO", OracleId::OraGraphQuery);
        tracker.record_assertion();
        if cursor_rejected {
            tracker.record_assertion();
        }
        tracker.record_assertion();
        tracker.finish();
    }
}
