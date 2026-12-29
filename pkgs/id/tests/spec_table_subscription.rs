//! Spec-derived test table for `id_core::graph::subscription` (#20793, #20785).
//!
//! Covers initial subscription config bounds, error classes, snapshot and
//! support-counted delta lifecycle (`Insert`/`Update`/`Retract`) with
//! `LiveView` verification, credit flow and `SlowConsumer` gap resets,
//! `PolicyEpochBump` and `ResumeTooOld` handling, `TooManyRows`, and forged
//! event digest rejection.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::graph::query::{
    GraphReadPolicy, Profile, Query, QueryError, Snapshot, StoredAssertion, TermPattern,
    TriplePattern, Variable,
};
use id_core::graph::subscription::{
    DeltaOp, GapReason, LiveView, ResumeCursor, SubConfig, SubError, SubEvent, Subscription,
};
use id_core::graph::term::{Term, Triple};
use id_core::id_shape::{ContentId, HashProfile};
use id_core::signed_envelope::{EnvelopeId, LogicalGraphId};

struct FixedPolicy {
    allowed: Vec<LogicalGraphId>,
    authority_gen: u64,
}

impl GraphReadPolicy for FixedPolicy {
    fn may_read(&self, graph: &LogicalGraphId) -> bool {
        self.allowed.contains(graph)
    }

    fn authority_generation(&self) -> u64 {
        self.authority_gen
    }
}

fn graph(seed: u8) -> LogicalGraphId {
    LogicalGraphId::new([seed; 32])
}

fn env_id(seed: u8) -> EnvelopeId {
    EnvelopeId::from_content_id(ContentId::new(HashProfile::RawBlake3_256, [seed; 32]))
}

fn typed(tag: u64, text: &str) -> Term {
    Term::Typed {
        type_tag: tag,
        bytes: text.as_bytes().to_vec(),
    }
}

fn assertion(rec: u8, idx: u32, g: LogicalGraphId, s: &str, p: &str, o: &str) -> StoredAssertion {
    StoredAssertion {
        record: env_id(rec),
        index: idx,
        graph: g,
        triple: Triple {
            subject: typed(1, s),
            predicate: typed(2, p),
            object: typed(1, o),
        },
        source_record: None,
    }
}

fn query_objects_for_pred(g: LogicalGraphId, pred_name: &str) -> Query {
    let o_var = Variable::new("o").unwrap();
    Query {
        patterns: vec![TriplePattern {
            graph: Some(g),
            subject: None,
            predicate: Some(TermPattern::Exact(typed(2, pred_name))),
            object: Some(TermPattern::Var(o_var.clone())),
        }],
        projection: vec![o_var],
        limit: None,
        cursor: None,
    }
}

#[test]
fn subscription_config_initial_and_error_class_table() {
    assert_eq!(
        SubConfig::INITIAL,
        SubConfig {
            initial_credits: 16,
            max_queued: 64,
            retained_batches: 64,
            max_rows: 10_000,
        }
    );
    let cases: [(SubError, &str); 4] = [
        (SubError::TooManyRows { limit: 10 }, "too_many_rows"),
        (SubError::Encoding, "encoding"),
        (SubError::CursorMismatch, "sub_cursor_mismatch"),
        (
            SubError::Query(QueryError::UnauthorizedGraph),
            "unauthorized_graph",
        ),
    ];
    for (err, expected) in cases {
        assert_eq!(err.class(), expected);
        assert!(!err.to_string().is_empty());
    }
}

#[test]
fn subscription_delta_insert_update_retract_and_live_view_sync() {
    let g1 = graph(1);
    let policy = FixedPolicy {
        allowed: vec![g1],
        authority_gen: 1,
    };
    let q = query_objects_for_pred(g1, "tag");

    let s0 = Snapshot::new(vec![assertion(1, 0, g1, "doc1", "tag", "rust")]);
    let mut sub = Subscription::register(q, &s0, &policy, &Profile::INITIAL, SubConfig::INITIAL)
        .unwrap();
    let mut view = LiveView::new(sub.query_digest());

    let ev0 = sub.poll();
    assert_eq!(ev0.len(), 1);
    assert!(matches!(ev0[0], SubEvent::Snapshot(_)));
    view.apply(&ev0[0]).unwrap();
    assert_eq!(view.rows(), sub.rows());

    // Add a second support for "rust" and a new row "cbor" -> Update + Insert.
    let s1 = Snapshot::new(vec![
        assertion(1, 0, g1, "doc1", "tag", "rust"),
        assertion(2, 0, g1, "doc2", "tag", "rust"),
        assertion(3, 0, g1, "doc3", "tag", "cbor"),
    ]);
    sub.update(&s1, &policy, &Profile::INITIAL).unwrap();
    let ev1 = sub.poll();
    assert_eq!(ev1.len(), 1);
    let SubEvent::Delta(ref batch1) = ev1[0] else {
        panic!("expected delta batch");
    };
    assert!(batch1
        .ops
        .iter()
        .any(|op| matches!(op, DeltaOp::Insert { values, .. } if values == &vec![typed(1, "cbor")])));
    assert!(batch1
        .ops
        .iter()
        .any(|op| matches!(op, DeltaOp::Update { values, added, .. } if values == &vec![typed(1, "rust")] && added.len() == 1)));
    view.apply(&ev1[0]).unwrap();
    assert_eq!(view.rows(), sub.rows());

    // Remove doc3 ("cbor") completely -> Retract.
    let s2 = Snapshot::new(vec![
        assertion(1, 0, g1, "doc1", "tag", "rust"),
        assertion(2, 0, g1, "doc2", "tag", "rust"),
    ]);
    sub.update(&s2, &policy, &Profile::INITIAL).unwrap();
    let ev2 = sub.poll();
    assert_eq!(ev2.len(), 1);
    let SubEvent::Delta(ref batch2) = ev2[0] else {
        panic!("expected retract delta");
    };
    assert!(batch2
        .ops
        .iter()
        .any(|op| matches!(op, DeltaOp::Retract { values, .. } if values == &vec![typed(1, "cbor")])));
    view.apply(&ev2[0]).unwrap();
    assert_eq!(view.rows(), sub.rows());
    assert_eq!(view.watermark(), Some(sub.watermark()));
}

#[test]
fn subscription_credits_slow_consumer_and_policy_epoch_bump() {
    let g1 = graph(1);
    let policy_v1 = FixedPolicy {
        allowed: vec![g1],
        authority_gen: 1,
    };
    let q = query_objects_for_pred(g1, "tag");
    let cfg = SubConfig {
        initial_credits: 0,
        max_queued: 1,
        retained_batches: 4,
        max_rows: 100,
    };

    let s0 = Snapshot::new(vec![assertion(1, 0, g1, "a", "tag", "v0")]);
    let mut sub = Subscription::register(q, &s0, &policy_v1, &Profile::INITIAL, cfg).unwrap();
    assert_eq!(sub.credits(), 0);
    assert!(sub.poll().is_empty());

    // Second queued event exceeds max_queued(1) -> SlowConsumer GapReset.
    let s1 = Snapshot::new(vec![assertion(2, 0, g1, "a", "tag", "v1")]);
    sub.update(&s1, &policy_v1, &Profile::INITIAL).unwrap();
    sub.grant(4);
    let events = sub.poll();
    assert_eq!(events.len(), 1);
    assert!(matches!(
        events[0],
        SubEvent::GapReset {
            reason: GapReason::SlowConsumer,
            ..
        }
    ));

    // Policy epoch bump triggers PolicyEpochBump GapReset.
    let policy_v2 = FixedPolicy {
        allowed: vec![g1],
        authority_gen: 2,
    };
    sub.update(&s1, &policy_v2, &Profile::INITIAL).unwrap();
    let bump_events = sub.poll();
    assert_eq!(bump_events.len(), 1);
    assert!(matches!(
        bump_events[0],
        SubEvent::GapReset {
            reason: GapReason::PolicyEpochBump { from: 1, to: 2 },
            ..
        }
    ));
}

#[test]
fn subscription_resume_history_too_many_rows_and_tamper_detection() {
    let g1 = graph(1);
    let policy = FixedPolicy {
        allowed: vec![g1],
        authority_gen: 1,
    };
    let q = query_objects_for_pred(g1, "tag");

    // TooManyRows rejection on register.
    let two_rows = Snapshot::new(vec![
        assertion(1, 0, g1, "a", "tag", "v1"),
        assertion(2, 0, g1, "b", "tag", "v2"),
    ]);
    let tight_rows = SubConfig {
        max_rows: 1,
        ..SubConfig::INITIAL
    };
    assert_eq!(
        Subscription::register(q.clone(), &two_rows, &policy, &Profile::INITIAL, tight_rows)
            .unwrap_err(),
        SubError::TooManyRows { limit: 1 }
    );

    // Resume from retained history vs ResumeTooOld vs forged cursor.
    let cfg = SubConfig {
        initial_credits: 16,
        max_queued: 16,
        retained_batches: 1,
        max_rows: 100,
    };
    let s0 = Snapshot::new(vec![assertion(1, 0, g1, "a", "tag", "v0")]);
    let mut sub = Subscription::register(q, &s0, &policy, &Profile::INITIAL, cfg).unwrap();
    let initial_ev = sub.poll().pop().unwrap();
    let c0 = initial_ev.cursor();

    let s1 = Snapshot::new(vec![assertion(2, 0, g1, "a", "tag", "v1")]);
    sub.update(&s1, &policy, &Profile::INITIAL).unwrap();
    let delta1 = sub.poll().pop().unwrap();

    // Tampered delta digest is rejected by LiveView.
    let mut view = LiveView::new(sub.query_digest());
    view.apply(&initial_ev).unwrap();
    if let SubEvent::Delta(mut bad_batch) = delta1 {
        bad_batch.digest[0] ^= 0xff;
        assert_eq!(
            view.apply(&SubEvent::Delta(bad_batch)).unwrap_err(),
            SubError::CursorMismatch
        );
    } else {
        panic!("expected delta");
    }

    // Advance past retained_batches(1) so c0 falls behind history -> ResumeTooOld.
    let s2 = Snapshot::new(vec![assertion(3, 0, g1, "a", "tag", "v2")]);
    sub.update(&s2, &policy, &Profile::INITIAL).unwrap();
    let _ = sub.poll();

    sub.resume(c0).unwrap();
    let reset = sub.poll();
    assert_eq!(reset.len(), 1);
    assert!(matches!(
        reset[0],
        SubEvent::GapReset {
            reason: GapReason::ResumeTooOld,
            ..
        }
    ));

    // Forged cursor with current seq and wrong digest -> CursorMismatch.
    let forged = ResumeCursor {
        seq: sub.head().seq,
        digest: [0xaa; 32],
    };
    assert_eq!(sub.resume(forged).unwrap_err(), SubError::CursorMismatch);
}
