//! Pass 5 Batch 19 (`204344`) property-based audit tests for `id_store::graph_live_feed`.
//!
//! Covers `GraphIndexLiveAdapter` session lifecycle invariants, unknown-session errors,
//! malformed wire byte refusal, authorization/zero-page refusal, `LiveFeedError` class
//! stability, and `IndexMaskedMatrix` freshness tracking across policy generations.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, missing_docs)]

use std::collections::BTreeSet;

use id_core::graph::accelerator::VisibilityScope;
use id_core::graph::live_query::SubQuerySpec;
use id_core::graph::live_sub::HostConfig;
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

fn encode_term(label: &str) -> Result<Vec<u8>, TestCaseError> {
    Term::typed(1, label.as_bytes().to_vec())
        .to_bytes()
        .map_err(|err| TestCaseError::fail(format!("Term::to_bytes failed: {err}")))
}

fn make_indexed_triple(
    rec: u8,
    graph: [u8; 32],
    subj: &str,
    pred: &str,
    obj: &str,
) -> Result<IndexedTriple, TestCaseError> {
    Ok(IndexedTriple {
        key: AssertionKey {
            record: [rec; 32],
            index: 0,
        },
        graph,
        subject: encode_term(subj)?,
        predicate: encode_term(pred)?,
        object: encode_term(obj)?,
    })
}

struct StaticPolicy {
    readable: BTreeSet<[u8; 32]>,
    authority_epoch: u64,
}

impl GraphReadPolicy for StaticPolicy {
    fn may_read(&self, graph: &LogicalGraphId) -> bool {
        self.readable.contains(graph.as_bytes())
    }

    fn authority_generation(&self) -> u64 {
        self.authority_epoch
    }

    fn disclosure_profile(&self) -> DisclosureProfile {
        DisclosureProfile::LowDisclosure
    }
}

struct ConstantAuthorizer {
    expected_cap: Vec<u8>,
    scope: [u8; 32],
    readable: BTreeSet<[u8; 32]>,
    authority_epoch: u64,
    max_rows: usize,
}

impl LiveSubAuthorizer for ConstantAuthorizer {
    fn authorize(&self, _spec: &SubQuerySpec, cap_proof: &[u8]) -> Option<AuthorizedSubscription> {
        if cap_proof != self.expected_cap.as_slice() {
            return None;
        }
        Some(AuthorizedSubscription {
            scope: self.scope,
            policy: Box::new(StaticPolicy {
                readable: self.readable.clone(),
                authority_epoch: self.authority_epoch,
            }),
            profile: Profile::INITIAL,
            max_rows: self.max_rows,
        })
    }
}

fn valid_query_ir() -> Result<Vec<u8>, TestCaseError> {
    let s = Variable::new("s")
        .map_err(|err| TestCaseError::fail(format!("Variable s failed: {err}")))?;
    let o = Variable::new("o")
        .map_err(|err| TestCaseError::fail(format!("Variable o failed: {err}")))?;
    let pred = Term::typed(1, b"rel".to_vec());
    let query = Query {
        patterns: vec![TriplePattern {
            graph: None,
            subject: Some(TermPattern::Var(s.clone())),
            predicate: Some(TermPattern::Exact(pred)),
            object: Some(TermPattern::Var(o.clone())),
        }],
        projection: vec![s, o],
        limit: None,
        cursor: None,
    };
    let spec = SubQuerySpec::new(query);
    spec.encode()
        .map_err(|err| TestCaseError::fail(format!("SubQuerySpec::encode failed: {err}")))
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(24))]

    #[test]
    fn session_handles_are_monotonic_and_close_is_idempotent(
        store_epoch in 1_u64..=100_u64,
        open_count in 1_usize..=16_usize,
        unknown_sid in 1000_u64..=9999_u64,
    ) {
        let dir = tempdir().map_err(|err| TestCaseError::fail(format!("tempdir failed: {err}")))?;
        let index = GraphIndex::open(dir.path().join("sessions.redb"))
            .map_err(|err| TestCaseError::fail(format!("GraphIndex::open failed: {err}")))?;
        let mut adapter = GraphIndexLiveAdapter::new(HostConfig {
            store_epoch,
            retention: 16,
            ring_cap: 8,
        });
        let auth = ConstantAuthorizer {
            expected_cap: b"allow".to_vec(),
            scope: [1_u8; 32],
            readable: BTreeSet::new(),
            authority_epoch: 1,
            max_rows: 32,
        };

        let mut handles = Vec::with_capacity(open_count);
        for expected in 1_u64..=u64::try_from(open_count).unwrap() {
            let sid = adapter.open_session();
            prop_assert_eq!(sid, expected);
            handles.push(sid);
        }

        let unknown_res = adapter.handle_client_bytes(unknown_sid, &index, &auth, &[]);
        match unknown_res {
            Err(LiveFeedError::UnknownSession(id)) => {
                prop_assert_eq!(id, unknown_sid);
                prop_assert_eq!(LiveFeedError::UnknownSession(id).class(), "unknown_session");
            }
            other => {
                return Err(TestCaseError::fail(format!(
                    "expected UnknownSession, got {other:?}"
                )));
            }
        }

        for sid in handles {
            prop_assert!(adapter.close_session(sid));
            prop_assert!(!adapter.close_session(sid));
            prop_assert!(matches!(
                adapter.handle_client_bytes(sid, &index, &auth, &[]),
                Err(LiveFeedError::UnknownSession(closed)) if closed == sid
            ));
        }
    }

    #[test]
    fn unauthorized_or_zero_page_registrations_are_refused_without_adding_feeds(
        bad_cap in prop::collection::vec(any::<u8>(), 0..=24),
        scope in any::<[u8; 32]>(),
        zero_max_rows in any::<bool>(),
    ) {
        prop_assume!(bad_cap.as_slice() != b"secret-cap");
        let dir = tempdir().map_err(|err| TestCaseError::fail(format!("tempdir failed: {err}")))?;
        let index = GraphIndex::open(dir.path().join("refuse.redb"))
            .map_err(|err| TestCaseError::fail(format!("GraphIndex::open failed: {err}")))?;
        let mut adapter = GraphIndexLiveAdapter::new(HostConfig {
            store_epoch: 1,
            retention: 16,
            ring_cap: 8,
        });
        let sid = adapter.open_session();
        let query_ir = valid_query_ir()?;

        // 1) Unauthorized capability proof => Refusal::Unavailable.
        let auth = ConstantAuthorizer {
            expected_cap: b"secret-cap".to_vec(),
            scope,
            readable: BTreeSet::new(),
            authority_epoch: 1,
            max_rows: if zero_max_rows { 0 } else { 32 },
        };
        let frames_unauth = adapter
            .handle_client_frame(
                sid,
                &index,
                &auth,
                ClientFrame::Register(SubRegister {
                    query_ir: query_ir.clone(),
                    cap_proof: bad_cap,
                    initial_credits: 4,
                    resume: None,
                    page_rows: 4,
                }),
            )
            .map_err(|err| TestCaseError::fail(format!("handle_client_frame failed: {err}")))?;
        prop_assert_eq!(
            frames_unauth,
            vec![HostFrame::Refused {
                sub_id: None,
                refusal: Refusal::Unavailable,
            }]
        );
        prop_assert_eq!(adapter.driver().feed_count(), 0);

        // 2) Valid capability with page_rows == 0 (or auth.max_rows == 0) is refused.
        let frames_zero = adapter
            .handle_client_frame(
                sid,
                &index,
                &auth,
                ClientFrame::Register(SubRegister {
                    query_ir,
                    cap_proof: b"secret-cap".to_vec(),
                    initial_credits: 4,
                    resume: None,
                    page_rows: 0,
                }),
            )
            .map_err(|err| TestCaseError::fail(format!("handle_client_frame failed: {err}")))?;
        let expected_refusal = if zero_max_rows {
            Refusal::Unavailable
        } else {
            Refusal::Malformed
        };
        prop_assert_eq!(
            frames_zero,
            vec![HostFrame::Refused {
                sub_id: None,
                refusal: expected_refusal,
            }]
        );
        prop_assert_eq!(adapter.driver().feed_count(), 0);
    }

    #[test]
    fn malformed_wire_bytes_return_malformed_refusal(
        garbage in prop::collection::vec(any::<u8>(), 0..=64),
    ) {
        prop_assume!(ClientFrame::decode(&garbage).is_err());
        let dir = tempdir().map_err(|err| TestCaseError::fail(format!("tempdir failed: {err}")))?;
        let index = GraphIndex::open(dir.path().join("malformed.redb"))
            .map_err(|err| TestCaseError::fail(format!("GraphIndex::open failed: {err}")))?;
        let mut adapter = GraphIndexLiveAdapter::new(HostConfig {
            store_epoch: 1,
            retention: 16,
            ring_cap: 8,
        });
        let sid = adapter.open_session();
        let auth = ConstantAuthorizer {
            expected_cap: b"ok".to_vec(),
            scope: [2_u8; 32],
            readable: BTreeSet::new(),
            authority_epoch: 1,
            max_rows: 16,
        };

        let frames = adapter
            .handle_client_bytes(sid, &index, &auth, &garbage)
            .map_err(|err| TestCaseError::fail(format!("handle_client_bytes failed: {err}")))?;
        prop_assert_eq!(
            frames,
            vec![HostFrame::Refused {
                sub_id: None,
                refusal: Refusal::Malformed,
            }]
        );
    }

    #[test]
    fn index_masked_matrix_detects_policy_generation_staleness(
        graph_id in any::<[u8; 32]>(),
        rec in 1_u8..=250_u8,
        subj in "[a-z]{1,10}",
        obj in "[a-z]{1,10}",
        epoch_a in 1_u64..=500_u64,
        epoch_delta in 1_u64..=500_u64,
    ) {
        let dir = tempdir().map_err(|err| TestCaseError::fail(format!("tempdir failed: {err}")))?;
        let index = GraphIndex::open(dir.path().join("matrix.redb"))
            .map_err(|err| TestCaseError::fail(format!("GraphIndex::open failed: {err}")))?;
        let triple = make_indexed_triple(rec, graph_id, &subj, "rel", &obj)?;
        index
            .rebuild([triple])
            .map_err(|err| TestCaseError::fail(format!("GraphIndex::rebuild failed: {err}")))?;

        let readable = BTreeSet::from([graph_id]);
        let policy_a = StaticPolicy {
            readable: readable.clone(),
            authority_epoch: epoch_a,
        };
        let scope = VisibilityScope::new([LogicalGraphId::new(graph_id)]);

        let masked = IndexMaskedMatrix::build(&index, &policy_a, &scope)
            .map_err(|err| TestCaseError::fail(format!("IndexMaskedMatrix::build failed: {err}")))?;
        prop_assert_eq!(masked.matrix().policy_epoch(), epoch_a);
        prop_assert!(masked.ensure_fresh(&index, &policy_a).is_ok());

        let policy_b = StaticPolicy {
            readable,
            authority_epoch: epoch_a.saturating_add(epoch_delta),
        };
        let stale = masked.ensure_fresh(&index, &policy_b);
        match stale {
            Err(LiveFeedError::StaleMask) => {
                prop_assert_eq!(LiveFeedError::StaleMask.class(), "stale_mask");
                prop_assert!(!LiveFeedError::StaleMask.to_string().is_empty());
            }
            other => {
                return Err(TestCaseError::fail(format!(
                    "expected StaleMask on epoch change, got {other:?}"
                )));
            }
        }
    }
}
