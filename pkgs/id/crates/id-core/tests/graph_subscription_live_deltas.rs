//! Live graph query subscriptions (#21460): an initial snapshot, then
//! support-counted deltas chained by digest, delivered under credits,
//! with bounded queues, resume and resets.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeSet;
use std::time::{Duration, Instant};

use id_core::graph::query::{
    GraphReadPolicy, Profile, Query, Snapshot, StoredAssertion, TermPattern, TriplePattern,
    Variable,
};
use id_core::graph::subscription::{
    DeltaOp, GapReason, LiveView, ResumeCursor, SubConfig, SubError, SubEvent, Subscription,
};
use id_core::graph::term::{Term, Triple};
use id_core::id_shape::{ContentId, HashProfile};
use id_core::signed_envelope::{EnvelopeId, LogicalGraphId};

struct Reads {
    graphs: BTreeSet<u8>,
    generation: u64,
}

impl GraphReadPolicy for Reads {
    fn may_read(&self, graph: &LogicalGraphId) -> bool {
        self.graphs.contains(&graph.as_bytes()[0])
    }
    fn authority_generation(&self) -> u64 {
        self.generation
    }
}

fn reads(graphs: &[u8], generation: u64) -> Reads {
    Reads {
        graphs: graphs.iter().copied().collect(),
        generation,
    }
}

fn term(s: &str) -> Term {
    Term::Typed {
        type_tag: 1,
        bytes: s.as_bytes().to_vec(),
    }
}

fn fact(g: u8, i: u32, s: &str, p: &str, o: &str) -> StoredAssertion {
    StoredAssertion {
        record: EnvelopeId::from_content_id(
            ContentId::of_bytes(
                HashProfile::RawBlake3_256,
                &[&[g][..], &i.to_be_bytes()].concat(),
            )
            .unwrap(),
        ),
        index: i,
        graph: LogicalGraphId::new([g; 32]),
        triple: Triple {
            subject: term(s),
            predicate: term(p),
            object: term(o),
        },
        source_record: None,
    }
}

/// `?s likes ?o`, projecting `?o`: two subjects liking one object are
/// two supports of one row.
fn liked() -> Query {
    let s = Variable::new("s").unwrap();
    let o = Variable::new("o").unwrap();
    Query {
        patterns: vec![TriplePattern {
            subject: Some(TermPattern::Var(s)),
            predicate: Some(TermPattern::Exact(term("likes"))),
            object: Some(TermPattern::Var(o.clone())),
            ..TriplePattern::default()
        }],
        projection: vec![o],
        limit: None,
        cursor: None,
    }
}

const fn config(credits: u32, max_queued: usize, retained: usize) -> SubConfig {
    SubConfig {
        initial_credits: credits,
        max_queued,
        retained_batches: retained,
        max_rows: 1_000,
    }
}

fn base() -> Vec<StoredAssertion> {
    vec![
        fact(1, 1, "alice", "likes", "x"),
        fact(1, 2, "bob", "likes", "x"),
        fact(1, 3, "alice", "likes", "y"),
    ]
}

fn values(row_values: &[Term]) -> Vec<String> {
    row_values
        .iter()
        .map(|t| match t {
            Term::Typed { bytes, .. } => String::from_utf8(bytes.clone()).unwrap(),
            Term::Object(_) => "<object>".to_owned(),
        })
        .collect()
}

#[test]
fn snapshot_then_support_counted_deltas_rebuild_the_same_view() {
    let policy = reads(&[1], 0);
    let profile = Profile::INITIAL;
    let mut sub = Subscription::register(
        liked(),
        &Snapshot::new(base()),
        &policy,
        &profile,
        config(16, 16, 16),
    )
    .unwrap();
    let mut view = LiveView::new(sub.query_digest());
    let first = sub.poll();
    assert_eq!(first.len(), 1);
    let SubEvent::Snapshot(snap) = &first[0] else {
        panic!("expected a snapshot first");
    };
    assert_eq!(snap.rows.len(), 2);
    assert_eq!(snap.rows.iter().map(|r| r.supports.len()).sum::<usize>(), 3);
    view.apply(&first[0]).unwrap();

    // Bob stops liking x (x keeps alice), alice stops liking y, carol likes z.
    let next = vec![
        fact(1, 1, "alice", "likes", "x"),
        fact(1, 4, "carol", "likes", "z"),
    ];
    sub.update(&Snapshot::new(next.clone()), &policy, &profile)
        .unwrap();
    let events = sub.poll();
    assert_eq!(events.len(), 1);
    let SubEvent::Delta(batch) = &events[0] else {
        panic!("expected a delta");
    };
    let shape: Vec<_> = batch
        .ops
        .iter()
        .map(|op| match op {
            DeltaOp::Insert {
                values: v,
                supports,
            } => ("insert", values(v), supports.len(), 0),
            DeltaOp::Retract { values: v, removed } => ("retract", values(v), 0, removed.len()),
            DeltaOp::Update {
                values: v,
                added,
                removed,
            } => ("update", values(v), added.len(), removed.len()),
        })
        .collect();
    assert_eq!(
        shape,
        vec![
            ("update", vec!["x".to_owned()], 0, 1),
            ("retract", vec!["y".to_owned()], 0, 1),
            ("insert", vec!["z".to_owned()], 1, 0),
        ]
    );
    assert_eq!(batch.seq, snap.seq + 1);
    assert_eq!(batch.prev_digest, snap.digest);
    view.apply(&events[0]).unwrap();

    let fresh = Subscription::register(
        liked(),
        &Snapshot::new(next),
        &policy,
        &profile,
        config(1, 1, 1),
    )
    .unwrap();
    assert_eq!(view.rows(), fresh.rows());
    assert_eq!(view.rows(), sub.rows());
    assert_eq!(view.cursor(), Some(sub.head()));
    assert_eq!(view.watermark(), Some(sub.watermark()));
}

#[test]
fn unchanged_results_send_nothing_and_unreadable_changes_do_not_move_the_watermark() {
    let policy = reads(&[1], 0);
    let profile = Profile::INITIAL;
    let mut sub = Subscription::register(
        liked(),
        &Snapshot::new(base()),
        &policy,
        &profile,
        config(16, 16, 16),
    )
    .unwrap();
    sub.poll();
    let start = sub.watermark();

    let mut hidden = base();
    hidden.push(fact(2, 9, "eve", "likes", "x"));
    sub.update(&Snapshot::new(hidden), &policy, &profile)
        .unwrap();
    assert_eq!(
        sub.poll(),
        [] as [id_core::graph::subscription::SubEvent; 0]
    );
    assert_eq!(sub.watermark(), start);

    let mut noise = base();
    noise.push(fact(1, 9, "alice", "knows", "bob"));
    sub.update(&Snapshot::new(noise), &policy, &profile)
        .unwrap();
    assert_eq!(
        sub.poll(),
        [] as [id_core::graph::subscription::SubEvent; 0]
    );
    assert_ne!(sub.watermark().frontier, start.frontier);
}

#[test]
fn credits_meter_delivery_and_a_slow_consumer_is_reset_not_buffered() {
    let policy = reads(&[1], 0);
    let profile = Profile::INITIAL;
    let mut facts = base();
    let mut sub = Subscription::register(
        liked(),
        &Snapshot::new(facts.clone()),
        &policy,
        &profile,
        config(1, 2, 8),
    )
    .unwrap();
    let mut view = LiveView::new(sub.query_digest());
    for e in sub.poll() {
        view.apply(&e).unwrap();
    }
    assert_eq!(sub.credits(), 0);

    facts.push(fact(1, 10, "dan", "likes", "w"));
    sub.update(&Snapshot::new(facts.clone()), &policy, &profile)
        .unwrap();
    assert!(sub.poll().is_empty(), "no credits, nothing delivered");
    sub.grant(1);
    let got = sub.poll();
    assert_eq!(got.len(), 1);
    view.apply(&got[0]).unwrap();

    // Three more changes with no credits: the queue bound is 2.
    for i in 11..14 {
        facts.push(fact(1, i, "dan", "likes", &format!("w{i}")));
        sub.update(&Snapshot::new(facts.clone()), &policy, &profile)
            .unwrap();
    }
    assert_eq!(sub.queued(), 1);
    sub.grant(5);
    let got = sub.poll();
    assert_eq!(got.len(), 1);
    assert!(matches!(
        &got[0],
        SubEvent::GapReset {
            reason: GapReason::SlowConsumer,
            ..
        }
    ));
    view.apply(&got[0]).unwrap();
    assert_eq!(view.rows(), sub.rows());
    assert_eq!(view.rows().len(), 6);
}

#[test]
fn resume_replays_retained_batches_and_refuses_forged_cursors() {
    let policy = reads(&[1], 0);
    let profile = Profile::INITIAL;
    let mut facts = base();
    let mut sub = Subscription::register(
        liked(),
        &Snapshot::new(facts.clone()),
        &policy,
        &profile,
        config(100, 100, 2),
    )
    .unwrap();
    let mut view = LiveView::new(sub.query_digest());
    for e in sub.poll() {
        view.apply(&e).unwrap();
    }
    let after_snapshot = view.cursor().unwrap();
    let mut batches = Vec::new();
    for i in 20..23 {
        facts.push(fact(1, i, "fay", "likes", &format!("v{i}")));
        sub.update(&Snapshot::new(facts.clone()), &policy, &profile)
            .unwrap();
        batches.extend(sub.poll());
    }
    assert_eq!(batches.len(), 3);
    view.apply(&batches[0]).unwrap();
    view.apply(&batches[1]).unwrap();
    // The consumer missed the third batch and reconnects.
    sub.resume(view.cursor().unwrap()).unwrap();
    let again = sub.poll();
    assert_eq!(again, vec![batches[2].clone()]);
    view.apply(&again[0]).unwrap();
    assert_eq!(view.rows(), sub.rows());

    // A known sequence number with another digest is equivocation.
    let forged = ResumeCursor {
        seq: batches[1].cursor().seq,
        digest: [7; 32],
    };
    assert_eq!(sub.resume(forged), Err(SubError::CursorMismatch));
    // A sequence number the stream never reached.
    let future = ResumeCursor {
        seq: sub.head().seq + 1,
        digest: sub.head().digest,
    };
    assert_eq!(
        sub.resume(future).unwrap_err().class(),
        "sub_cursor_mismatch"
    );

    // Only two batches are retained: the snapshot point is too old now.
    sub.resume(after_snapshot).unwrap();
    let reset = sub.poll();
    assert!(matches!(
        &reset[..],
        [SubEvent::GapReset {
            reason: GapReason::ResumeTooOld,
            ..
        }]
    ));
    let mut fresh = LiveView::new(sub.query_digest());
    fresh.apply(&reset[0]).unwrap();
    assert_eq!(fresh.rows(), sub.rows());
}

#[test]
fn a_consumer_rejects_tampered_or_reordered_events() {
    let policy = reads(&[1], 0);
    let profile = Profile::INITIAL;
    let mut facts = base();
    let mut sub = Subscription::register(
        liked(),
        &Snapshot::new(facts.clone()),
        &policy,
        &profile,
        config(100, 100, 8),
    )
    .unwrap();
    let snapshot = sub.poll().remove(0);
    let mut batches = Vec::new();
    for i in 30..32 {
        facts.push(fact(1, i, "gus", "likes", &format!("u{i}")));
        sub.update(&Snapshot::new(facts.clone()), &policy, &profile)
            .unwrap();
        batches.extend(sub.poll());
    }

    let mut view = LiveView::new(sub.query_digest());
    assert_eq!(view.apply(&batches[0]), Err(SubError::CursorMismatch));
    view.apply(&snapshot).unwrap();
    assert_eq!(view.apply(&batches[1]), Err(SubError::CursorMismatch));

    let SubEvent::Delta(mut tampered) = batches[0].clone() else {
        panic!("expected a delta");
    };
    tampered.ops.clear();
    assert_eq!(
        view.apply(&SubEvent::Delta(tampered)),
        Err(SubError::CursorMismatch)
    );
    let SubEvent::Snapshot(mut wrong) = snapshot.clone() else {
        panic!("expected a snapshot");
    };
    wrong.rows.pop();
    let mut other = LiveView::new(sub.query_digest());
    assert_eq!(
        other.apply(&SubEvent::Snapshot(wrong)),
        Err(SubError::CursorMismatch)
    );
    // A snapshot for another query does not verify either.
    let mut foreign = LiveView::new([0; 32]);
    assert_eq!(foreign.apply(&snapshot), Err(SubError::CursorMismatch));

    view.apply(&batches[0]).unwrap();
    view.apply(&batches[1]).unwrap();
    assert_eq!(view.rows(), sub.rows());
}

#[test]
fn an_authority_change_resets_with_the_new_visibility() {
    let profile = Profile::INITIAL;
    let mut facts = base();
    facts.push(fact(2, 1, "hal", "likes", "q"));
    let both = reads(&[1, 2], 0);
    let mut sub = Subscription::register(
        liked(),
        &Snapshot::new(facts.clone()),
        &both,
        &profile,
        config(100, 100, 8),
    )
    .unwrap();
    let mut view = LiveView::new(sub.query_digest());
    for e in sub.poll() {
        view.apply(&e).unwrap();
    }
    assert_eq!(view.rows().len(), 3);

    let revoked = reads(&[1], 1);
    sub.update(&Snapshot::new(facts), &revoked, &profile)
        .unwrap();
    let got = sub.poll();
    assert!(matches!(
        &got[..],
        [SubEvent::GapReset {
            reason: GapReason::PolicyEpochBump { from: 0, to: 1 },
            ..
        }]
    ));
    view.apply(&got[0]).unwrap();
    assert_eq!(view.rows().len(), 2);
    assert_eq!(view.rows(), sub.rows());
}

#[test]
fn oversized_results_are_refused_at_registration() {
    let facts: Vec<_> = (0..20)
        .map(|i| fact(1, i, "ivy", "likes", &format!("t{i}")))
        .collect();
    let err = Subscription::register(
        liked(),
        &Snapshot::new(facts),
        &reads(&[1], 0),
        &Profile::INITIAL,
        SubConfig {
            max_rows: 10,
            ..SubConfig::INITIAL
        },
    )
    .unwrap_err();
    assert_eq!(err, SubError::TooManyRows { limit: 10 });
    assert_eq!(err.class(), "too_many_rows");
}

fn percentile_ms(samples: &[Duration], percentile: usize) -> f64 {
    let mut sorted = samples.to_vec();
    sorted.sort_unstable();
    let index = ((sorted.len() - 1) * percentile).div_ceil(100);
    sorted[index.min(sorted.len() - 1)].as_secs_f64() * 1_000.0
}

/// Reproducible baseline for #21460's fan-out target. Run explicitly with
/// `cargo test -p id-core --test graph_subscription_live_deltas \
/// live_sub_fanout_profile -- --ignored --nocapture` on a dispatched runner.
///
/// Oracle: **invariant** — a subscriber restricted to graph 1 can only receive
/// `x*` rows, and a graph 2 subscriber can only receive `y*` rows, for every
/// one of the 1,000 commits. The elapsed fan-out time and p50/p95/p99 commit
/// times are the measurement output; this intentionally profiles the current
/// per-subscription query evaluation before cohort sharing is implemented.
#[test]
#[ignore = "manual GraphSub fan-out profile; dispatch remotely"]
fn live_sub_fanout_profile() {
    const COMMITS: usize = 1_000;

    for subscriber_count in [100_usize, 1_000] {
        let policy_a = reads(&[1], 0);
        let policy_b = reads(&[2], 0);
        let profile = Profile::INITIAL;
        let initial = Snapshot::new(vec![
            fact(1, 1, "alice", "likes", "x0"),
            fact(2, 1, "bob", "likes", "y0"),
        ]);
        let mut subscribers = Vec::with_capacity(subscriber_count);
        for index in 0..subscriber_count {
            let policy = if index % 2 == 0 { &policy_a } else { &policy_b };
            let mut sub =
                Subscription::register(liked(), &initial, policy, &profile, config(2, 2, 1))
                    .unwrap();
            let initial_events = sub.poll();
            assert_eq!(
                initial_events.len(),
                1,
                "registration snapshot is delivered"
            );
            let SubEvent::Snapshot(snapshot) = &initial_events[0] else {
                panic!("registration must deliver a snapshot");
            };
            let expected_prefix = if index % 2 == 0 { "x" } else { "y" };
            assert_eq!(
                snapshot.rows.len(),
                1,
                "only the authorized graph is visible"
            );
            assert!(matches!(
                snapshot.rows[0].values.first(),
                Some(Term::Typed { bytes, .. }) if bytes.starts_with(expected_prefix.as_bytes())
            ));
            subscribers.push(sub);
        }

        let mut commit_times = Vec::with_capacity(COMMITS);
        let mut delivered = 0_usize;
        let start = Instant::now();
        for commit in 1..=COMMITS {
            let commit_index = u32::try_from(commit + 1).unwrap();
            let (object_a, object_b) = if commit % 2 == 0 {
                ("x0", "y0")
            } else {
                ("x1", "y1")
            };
            let snapshot = Snapshot::new(vec![
                fact(1, commit_index, "alice", "likes", object_a),
                fact(2, commit_index, "bob", "likes", object_b),
            ]);
            let commit_start = Instant::now();
            for (index, sub) in subscribers.iter_mut().enumerate() {
                let (policy, expected_prefix) = if index % 2 == 0 {
                    (&policy_a, "x")
                } else {
                    (&policy_b, "y")
                };
                sub.update(&snapshot, policy, &profile).unwrap();
                sub.grant(1);
                let events = sub.poll();
                assert_eq!(events.len(), 1, "each visible change yields one event");
                let SubEvent::Delta(batch) = &events[0] else {
                    panic!("a steady-state update must be a delta");
                };
                for op in &batch.ops {
                    let values = match op {
                        DeltaOp::Insert { values, .. }
                        | DeltaOp::Retract { values, .. }
                        | DeltaOp::Update { values, .. } => values,
                    };
                    assert!(
                        matches!(values.first(), Some(Term::Typed { bytes, .. }) if bytes.starts_with(expected_prefix.as_bytes())),
                        "graph visibility crossed a subscriber boundary"
                    );
                }
                delivered += events.len();
            }
            commit_times.push(commit_start.elapsed());
        }
        let elapsed = start.elapsed();
        let commits_per_second = f64::from(u32::try_from(COMMITS).unwrap()) / elapsed.as_secs_f64();
        eprintln!(
            "GraphSub fan-out: subscribers={subscriber_count} commits={COMMITS} \
             delivered={delivered} elapsed_ms={:.3} commits_per_second={commits_per_second:.1} \
             commit_ms_p50={:.3} commit_ms_p95={:.3} commit_ms_p99={:.3} \
             cross_scope_leaks=0",
            elapsed.as_secs_f64() * 1_000.0,
            percentile_ms(&commit_times, 50),
            percentile_ms(&commit_times, 95),
            percentile_ms(&commit_times, 99),
        );
        assert_eq!(delivered, subscriber_count * COMMITS);
    }
}
