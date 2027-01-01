//! Property-based audit tests for `id_store::graph_live_feed`.
//!
//! Validates `GraphIndexLiveAdapter` session lifecycle, unknown-session and
//! malformed wire-frame handling, zero-budget/zero-page refusal invariants,
//! subscription and visibility-key revocation idempotence, and
//! `IndexMaskedMatrix` policy-epoch and frontier staleness detection.

use std::collections::BTreeSet;

use id_core::graph::accelerator::VisibilityScope;
use id_core::graph::live_query::{QueryFeed, SubQuerySpec};
use id_core::graph::live_sub::{EndReason, HostConfig};
use id_core::graph::live_sub_wire::{ClientFrame, HostFrame, Refusal, SubRegister};
use id_core::graph::query::{
    DisclosureProfile, GraphReadPolicy, Profile, Query, TermPattern, TriplePattern, Variable,
};
use id_core::graph::term::Term;
use id_core::signed_envelope::LogicalGraphId;
use id_store::graph_index::{AssertionKey, GraphIndex, IndexedTriple};
use id_store::graph_live_feed::{
    AuthorizedSubscription, GraphIndexLiveAdapter, IndexMaskedMatrix, LiveFeedError,
    LiveSubAuthorizer,
};
use proptest::prelude::*;
use tempfile::tempdir;

struct StaticPolicy {
    graphs: BTreeSet<[u8; 32]>,
    epoch: u64,
}

impl GraphReadPolicy for StaticPolicy {
    fn may_read(&self, g: &LogicalGraphId) -> bool {
        self.graphs.contains(g.as_bytes())
    }

    fn authority_generation(&self) -> u64 {
        self.epoch
    }

    fn disclosure_profile(&self) -> DisclosureProfile {
        DisclosureProfile::LowDisclosure
    }
}

struct TestAuthorizer {
    scope: [u8; 32],
    graphs: BTreeSet<[u8; 32]>,
    epoch: u64,
    max_rows: usize,
}

impl LiveSubAuthorizer for TestAuthorizer {
    fn authorize(&self, _spec: &SubQuerySpec, cap: &[u8]) -> Option<AuthorizedSubscription> {
        (cap == b"allow").then(|| AuthorizedSubscription {
            scope: self.scope,
            policy: Box::new(StaticPolicy {
                graphs: self.graphs.clone(),
                epoch: self.epoch,
            }),
            profile: Profile::INITIAL,
            max_rows: self.max_rows,
        })
    }
}

fn make_term(s: &str) -> Term {
    Term::typed(1, s.as_bytes().to_vec())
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

fn build_sample_query() -> Result<Query, TestCaseError> {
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
    fn session_lifecycle_open_close_and_unknown_session_rejection(
        count in 1usize..=16usize,
        close_mask in prop::collection::vec(any::<bool>(), 1..=16),
    ) {
        let dir = tempdir().map_err(|err| TestCaseError::fail(format!("tempdir: {err}")))?;
        let index = GraphIndex::open(dir.path().join("idx.redb"))
            .map_err(|err| TestCaseError::fail(format!("open index: {err}")))?;
        let mut adapter = GraphIndexLiveAdapter::new(default_host_config());
        let auth = TestAuthorizer {
            scope: [1u8; 32],
            graphs: BTreeSet::from([[1u8; 32]]),
            epoch: 1,
            max_rows: 32,
        };

        let mut handles = Vec::with_capacity(count);
        for i in 0..count {
            let sid = adapter.open_session();
            let expected = u64::try_from(i + 1).unwrap_or(u64::MAX);
            prop_assert_eq!(sid, expected);
            handles.push(sid);
        }

        for (idx, &sid) in handles.iter().enumerate() {
            if close_mask.get(idx).copied().unwrap_or(false) {
                prop_assert!(adapter.close_session(sid));
                prop_assert!(!adapter.close_session(sid));
                let res = adapter.handle_client_bytes(sid, &index, &auth, &[]);
                match res {
                    Err(LiveFeedError::UnknownSession(got)) => {
                        prop_assert_eq!(got, sid);
                        prop_assert_eq!(LiveFeedError::UnknownSession(got).class(), "unknown_session");
                    }
                    other => {
                        return Err(TestCaseError::fail(format!(
                            "expected UnknownSession({sid}), got {other:?}"
                        )));
                    }
                }
            }
        }

        let bogus = u64::try_from(count + 99).unwrap_or(u64::MAX);
        prop_assert!(!adapter.close_session(bogus));
    }

    #[test]
    fn malformed_wire_bytes_and_invalid_register_params_never_panic(
        raw_bytes in prop::collection::vec(any::<u8>(), 0..=96),
        scope_byte in any::<u8>(),
    ) {
        let dir = tempdir().map_err(|err| TestCaseError::fail(format!("tempdir: {err}")))?;
        let index = GraphIndex::open(dir.path().join("idx.redb"))
            .map_err(|err| TestCaseError::fail(format!("open index: {err}")))?;
        let mut adapter = GraphIndexLiveAdapter::new(default_host_config());
        let sid = adapter.open_session();

        let auth_zero_rows = TestAuthorizer {
            scope: [scope_byte; 32],
            graphs: BTreeSet::from([[1u8; 32]]),
            epoch: 1,
            max_rows: 0,
        };
        let auth_ok = TestAuthorizer {
            scope: [scope_byte; 32],
            graphs: BTreeSet::from([[1u8; 32]]),
            epoch: 1,
            max_rows: 32,
        };

        let frames = adapter
            .handle_client_bytes(sid, &index, &auth_ok, &raw_bytes)
            .map_err(|err| TestCaseError::fail(format!("handle_client_bytes: {err}")))?;
        if ClientFrame::decode(&raw_bytes).is_err() {
            prop_assert_eq!(
                frames,
                vec![HostFrame::Refused {
                    sub_id: None,
                    refusal: Refusal::Malformed,
                }]
            );
        }

        let query = build_sample_query()?;
        let qir = SubQuerySpec::new(query)
            .encode()
            .map_err(|err| TestCaseError::fail(format!("encode SubQuerySpec: {err}")))?;

        let zero_page_frames = adapter
            .handle_client_frame(
                sid,
                &index,
                &auth_ok,
                ClientFrame::Register(SubRegister {
                    query_ir: qir.clone(),
                    cap_proof: b"allow".to_vec(),
                    resume: None,
                    initial_credits: 4,
                    page_rows: 0,
                }),
            )
            .map_err(|err| TestCaseError::fail(format!("zero page_rows: {err}")))?;
        prop_assert_eq!(
            zero_page_frames,
            vec![HostFrame::Refused {
                sub_id: None,
                refusal: Refusal::Malformed,
            }]
        );

        let zero_max_rows_frames = adapter
            .handle_client_frame(
                sid,
                &index,
                &auth_zero_rows,
                ClientFrame::Register(SubRegister {
                    query_ir: qir.clone(),
                    cap_proof: b"allow".to_vec(),
                    resume: None,
                    initial_credits: 4,
                    page_rows: 8,
                }),
            )
            .map_err(|err| TestCaseError::fail(format!("zero max_rows: {err}")))?;
        prop_assert_eq!(
            zero_max_rows_frames,
            vec![HostFrame::Refused {
                sub_id: None,
                refusal: Refusal::Unavailable,
            }]
        );

        let denied_frames = adapter
            .handle_client_frame(
                sid,
                &index,
                &auth_ok,
                ClientFrame::Register(SubRegister {
                    query_ir: qir,
                    cap_proof: b"deny".to_vec(),
                    resume: None,
                    initial_credits: 4,
                    page_rows: 8,
                }),
            )
            .map_err(|err| TestCaseError::fail(format!("denied cap: {err}")))?;
        prop_assert_eq!(
            denied_frames,
            vec![HostFrame::Refused {
                sub_id: None,
                refusal: Refusal::Unavailable,
            }]
        );
    }

    #[test]
    fn register_and_revoke_sub_and_vis_key_cleanup(
        scope_byte in any::<u8>(),
        initial_credits in 1u64..=16u64,
        page_rows in 1u32..=32u32,
    ) {
        let dir = tempdir().map_err(|err| TestCaseError::fail(format!("tempdir: {err}")))?;
        let index = GraphIndex::open(dir.path().join("idx.redb"))
            .map_err(|err| TestCaseError::fail(format!("open index: {err}")))?;
        let g1 = [1u8; 32];
        let triple = make_indexed(1, 0, g1, "alice", "rel", "bob")?;
        index
            .rebuild([triple])
            .map_err(|err| TestCaseError::fail(format!("rebuild index: {err}")))?;

        let mut adapter = GraphIndexLiveAdapter::new(default_host_config());
        let sid1 = adapter.open_session();
        let sid2 = adapter.open_session();
        let scope = [scope_byte; 32];
        let auth = TestAuthorizer {
            scope,
            graphs: BTreeSet::from([g1]),
            epoch: 1,
            max_rows: 64,
        };
        let query = build_sample_query()?;
        let expected_vk = QueryFeed::new(&scope, query.clone(), 64).vis_key();
        let qir = SubQuerySpec::new(query)
            .encode()
            .map_err(|err| TestCaseError::fail(format!("encode SubQuerySpec: {err}")))?;

        let frames1 = adapter
            .handle_client_frame(
                sid1,
                &index,
                &auth,
                ClientFrame::Register(SubRegister {
                    query_ir: qir.clone(),
                    cap_proof: b"allow".to_vec(),
                    resume: None,
                    initial_credits,
                    page_rows,
                }),
            )
            .map_err(|err| TestCaseError::fail(format!("register sid1: {err}")))?;
        let sub1 = frames1.iter().find_map(|f| match f {
            HostFrame::Registered { sub_id } => Some(*sub_id),
            _ => None,
        });
        let sub1 = sub1.ok_or_else(|| TestCaseError::fail("expected Registered for sid1"))?;

        let frames2 = adapter
            .handle_client_frame(
                sid2,
                &index,
                &auth,
                ClientFrame::Register(SubRegister {
                    query_ir: qir,
                    cap_proof: b"allow".to_vec(),
                    resume: None,
                    initial_credits,
                    page_rows,
                }),
            )
            .map_err(|err| TestCaseError::fail(format!("register sid2: {err}")))?;
        let sub2 = frames2.iter().find_map(|f| match f {
            HostFrame::Registered { sub_id } => Some(*sub_id),
            _ => None,
        });
        let sub2 = sub2.ok_or_else(|| TestCaseError::fail("expected Registered for sid2"))?;
        prop_assert_ne!(sub1, sub2);

        let rev1 = adapter.revoke_sub(sub1);
        match rev1 {
            Some((got_sid, got_frames)) => {
                prop_assert_eq!(got_sid, sid1);
                prop_assert!(got_frames.iter().any(|f| matches!(
                    f,
                    HostFrame::Terminated { sub_id, reason: EndReason::Revoked } if *sub_id == sub1
                )), "expected HostFrame::Terminated");
            }
            None => return Err(TestCaseError::fail("expected Some from revoke_sub(sub1)")),
        }
        prop_assert!(adapter.revoke_sub(sub1).is_none());

        let rev_vk = adapter.revoke_vis_key(&expected_vk);
        prop_assert!(rev_vk.iter().any(|(got_sid, got_frames)| {
            *got_sid == sid2
                && got_frames.iter().any(|f| matches!(
                    f,
                    HostFrame::Terminated { sub_id, reason: EndReason::Revoked } if *sub_id == sub2
                ))
        }), "expected HostFrame::Terminated");
        prop_assert!(adapter.revoke_vis_key(&expected_vk).is_empty());
    }

    #[test]
    fn index_masked_matrix_freshness_across_policy_epochs_and_commits(
        epoch in 0u64..=10_000u64,
        epoch_delta in 1u64..=500u64,
        rec_a in 1u8..=100u8,
        rec_b in 101u8..=200u8,
    ) {
        let dir = tempdir().map_err(|err| TestCaseError::fail(format!("tempdir: {err}")))?;
        let index = GraphIndex::open(dir.path().join("idx.redb"))
            .map_err(|err| TestCaseError::fail(format!("open index: {err}")))?;
        let g1 = [1u8; 32];
        let g2 = [2u8; 32];
        let t1 = make_indexed(rec_a, 0, g1, "s1", "rel", "o1")?;
        let t2 = make_indexed(rec_b, 0, g2, "s2", "rel", "o2")?;
        index
            .rebuild([t1.clone(), t2.clone()])
            .map_err(|err| TestCaseError::fail(format!("rebuild initial: {err}")))?;

        let policy_same = StaticPolicy {
            graphs: BTreeSet::from([g1]),
            epoch,
        };
        let scope = VisibilityScope::new([LogicalGraphId::new(g1)]);
        let mask = IndexMaskedMatrix::build(&index, &policy_same, &scope)
            .map_err(|err| TestCaseError::fail(format!("build mask: {err}")))?;

        prop_assert!(mask.ensure_fresh(&index, &policy_same).is_ok());

        let policy_bumped = StaticPolicy {
            graphs: BTreeSet::from([g1]),
            epoch: epoch.wrapping_add(epoch_delta),
        };
        let stale_epoch = mask.ensure_fresh(&index, &policy_bumped);
        prop_assert!(matches!(stale_epoch, Err(LiveFeedError::StaleMask)));

        let t3 = make_indexed(rec_a.wrapping_add(1), 1, g1, "s3", "rel", "o3")?;
        index
            .rebuild([t1, t2, t3])
            .map_err(|err| TestCaseError::fail(format!("rebuild updated: {err}")))?;
        let stale_frontier = mask.ensure_fresh(&index, &policy_same);
        prop_assert!(matches!(stale_frontier, Err(LiveFeedError::StaleMask)));
    }

    #[test]
    fn live_feed_error_display_and_class_are_non_empty(sid in any::<u64>()) {
        let errs = [
            (LiveFeedError::InvalidTermEncoding, "invalid_term_encoding"),
            (LiveFeedError::UnknownSession(sid), "unknown_session"),
            (LiveFeedError::StaleMask, "stale_mask"),
        ];
        for (err, expected_class) in errs {
            prop_assert_eq!(err.class(), expected_class);
            prop_assert!(!err.to_string().is_empty());
        }
    }
}
