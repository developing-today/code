//! Query feeds for live graph subscriptions (#21460): a real conjunctive
//! query, evaluated under a read policy, feeding the `live_sub` host.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::many_single_char_names
)]

use std::collections::BTreeSet;
use std::time::{Duration, Instant};

use id_core::graph::live_query::{
    FeedDriver, FeedError, QueryFeed, decode_row_key, query_vis_key, row_key, support_of,
};
use id_core::graph::live_sub::{
    DeltaOp, GapReason, HostConfig, LiveSubHost, Registration, SubEvent, SubId,
};
use id_core::graph::query::{
    GraphReadPolicy, Profile, Query, Snapshot, StoredAssertion, TermPattern, TriplePattern,
    Variable,
};
use id_core::graph::term::{Term, Triple};
use id_core::id_shape::{ContentId, HashProfile};
use id_core::signed_envelope::{EnvelopeId, LogicalGraphId};
use proptest::prelude::*;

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

fn text(t: &Term) -> String {
    match t {
        Term::Typed { bytes, .. } => String::from_utf8(bytes.clone()).unwrap(),
        Term::Object(_) => "<object>".to_owned(),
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

fn var(name: &str) -> Variable {
    Variable::new(name).unwrap()
}

fn pattern(s: TermPattern, p: &str, o: TermPattern) -> TriplePattern {
    TriplePattern {
        subject: Some(s),
        predicate: Some(TermPattern::Exact(term(p))),
        object: Some(o),
        ..TriplePattern::default()
    }
}

/// `?s likes ?o`, projecting `?o`: two subjects liking one object are two
/// supports of one row.
fn liked() -> Query {
    Query {
        patterns: vec![pattern(
            TermPattern::Var(var("s")),
            "likes",
            TermPattern::Var(var("o")),
        )],
        projection: vec![var("o")],
        limit: None,
        cursor: None,
    }
}

/// `?a knows ?b . ?b likes ?o`, projecting `?a ?o`.
fn friend_likes() -> Query {
    Query {
        patterns: vec![
            pattern(
                TermPattern::Var(var("a")),
                "knows",
                TermPattern::Var(var("b")),
            ),
            pattern(
                TermPattern::Var(var("b")),
                "likes",
                TermPattern::Var(var("o")),
            ),
        ],
        projection: vec![var("a"), var("o")],
        limit: None,
        cursor: None,
    }
}

fn host() -> LiveSubHost {
    LiveSubHost::new(HostConfig {
        store_epoch: 1,
        retention: 16,
        ring_cap: 16,
    })
}

fn subscribe(host: &mut LiveSubHost, feed: &QueryFeed) -> SubId {
    host.register(Registration {
        vis_key: feed.vis_key(),
        initial_credits: 16,
        resume: None,
        page_rows: 100,
    })
    .unwrap()
}

/// Polls a fresh subscription's snapshot, returning each row's projected
/// values and support count.
fn snapshot(host: &mut LiveSubHost, id: SubId) -> (Vec<(Vec<String>, usize)>, bool) {
    let SubEvent::SnapshotPage {
        rows,
        complete,
        reset,
        ..
    } = host.poll(id).unwrap()
    else {
        panic!("expected a snapshot page");
    };
    assert!(complete);
    let rows = rows
        .iter()
        .map(|row| {
            assert_eq!(row.value, Vec::<u8>::new());
            let values = decode_row_key(&row.key).unwrap();
            (values.iter().map(text).collect(), row.support.len())
        })
        .collect();
    (rows, reset)
}

fn ops(host: &mut LiveSubHost, id: SubId) -> Vec<DeltaOp> {
    match host.poll(id).unwrap() {
        SubEvent::Delta { batch, .. } => batch.ops.clone(),
        other => panic!("expected a delta, got {other:?}"),
    }
}

fn key(values: &[&str]) -> Vec<u8> {
    row_key(&values.iter().map(|v| term(v)).collect::<Vec<_>>()).unwrap()
}

fn base() -> Vec<StoredAssertion> {
    vec![
        fact(1, 1, "alice", "likes", "x"),
        fact(1, 2, "bob", "likes", "x"),
        fact(1, 3, "alice", "likes", "y"),
    ]
}

fn liked_facts(mask: u8) -> Vec<StoredAssertion> {
    (0u8..8)
        .filter(|index| mask & (1 << index) != 0)
        .map(|index| {
            fact(
                1,
                u32::from(index) + 1,
                &format!("subject-{index}"),
                "likes",
                &format!("object-{}", index % 3),
            )
        })
        .collect()
}

fn join_facts(mask: u8) -> Vec<StoredAssertion> {
    let mut facts = Vec::new();
    for edge in 0u8..4 {
        if mask & (1 << edge) != 0 {
            facts.push(fact(
                1,
                u32::from(edge) + 1,
                &format!("a{}", edge / 2),
                "knows",
                &format!("b{}", edge % 2),
            ));
        }
        let like_bit = edge + 4;
        if mask & (1 << like_bit) != 0 {
            facts.push(fact(
                1,
                u32::from(like_bit) + 1,
                &format!("b{}", edge / 2),
                "likes",
                &format!("tea{}", edge % 2),
            ));
        }
    }
    facts
}

#[test]
fn first_refresh_seeds_the_view_and_later_ones_commit_only_changes() {
    let policy = reads(&[1], 0);
    let mut host = host();
    let mut feed = QueryFeed::new(&[9; 32], liked(), 1_000);
    let seeded = feed
        .refresh(
            &Snapshot::new(base()),
            &policy,
            &Profile::INITIAL,
            &mut host,
        )
        .unwrap();
    assert_eq!((seeded.asserted, seeded.withdrawn), (3, 0));
    assert!(!seeded.policy_reset);
    assert_eq!(seeded.head.unwrap().log_seq, 1);

    let id = subscribe(&mut host, &feed);
    let (rows, reset) = snapshot(&mut host, id);
    assert!(!reset);
    assert_eq!(
        rows,
        vec![(vec!["x".to_owned()], 2), (vec!["y".to_owned()], 1)]
    );

    // Bob stops liking x (x keeps alice), alice stops liking y, carol
    // likes z.
    let next = vec![
        fact(1, 1, "alice", "likes", "x"),
        fact(1, 4, "carol", "likes", "z"),
    ];
    let outcome = feed
        .refresh(
            &Snapshot::new(next.clone()),
            &policy,
            &Profile::INITIAL,
            &mut host,
        )
        .unwrap();
    assert_eq!((outcome.asserted, outcome.withdrawn), (1, 2));
    let got = ops(&mut host, id);
    assert_eq!(got.len(), 3);
    assert!(
        matches!(&got[0], DeltaOp::Update { key: k, support, .. } if *k == key(&["x"]) && support.len() == 1)
    );
    assert!(matches!(&got[1], DeltaOp::Retract { key: k, .. } if *k == key(&["y"])));
    assert!(matches!(&got[2], DeltaOp::Insert { key: k, .. } if *k == key(&["z"])));

    // The same result again commits nothing and wakes no subscriber.
    let same = feed
        .refresh(&Snapshot::new(next), &policy, &Profile::INITIAL, &mut host)
        .unwrap();
    assert_eq!(same.head, None);
    assert_eq!((same.asserted, same.withdrawn), (0, 0));
    assert!(matches!(host.poll(id).unwrap(), SubEvent::Heartbeat { .. }));
    assert_eq!(feed.rows().len(), 2);
}

#[test]
fn one_pattern_refresh_spends_query_budget_only_on_changed_assertions() {
    let policy = reads(&[1], 0);
    let mut host = host();
    let mut feed = QueryFeed::new(&[9; 32], liked(), 1_000);
    feed.refresh(
        &Snapshot::new(base()),
        &policy,
        &Profile::INITIAL,
        &mut host,
    )
    .unwrap();

    // One old assertion is removed and one new assertion is added. A full
    // evaluation of the three-row snapshot exceeds this budget; evaluating
    // only the two changed assertions does not.
    let next = Snapshot::new(vec![
        fact(1, 1, "alice", "likes", "x"),
        fact(1, 2, "bob", "likes", "x"),
        fact(1, 4, "carol", "likes", "z"),
    ]);
    let profile = Profile {
        max_steps: 2,
        ..Profile::INITIAL
    };
    let outcome = feed.refresh(&next, &policy, &profile, &mut host).unwrap();

    assert_eq!((outcome.asserted, outcome.withdrawn), (1, 1));
    assert_eq!(feed.rows(), vec![(key(&["x"]), 2), (key(&["z"]), 1)]);
}

#[test]
fn duplicate_cross_graph_supports_fall_back_to_full_evaluation() {
    let policy = reads(&[1, 2], 0);
    let first = fact(1, 1, "alice", "likes", "x");
    let mut second_graph = first.clone();
    second_graph.graph = LogicalGraphId::new([2; 32]);
    let mut host = host();
    let mut feed = QueryFeed::new(&[9; 32], liked(), 1_000);
    feed.refresh(
        &Snapshot::new(vec![first, second_graph.clone()]),
        &policy,
        &Profile::INITIAL,
        &mut host,
    )
    .unwrap();

    let outcome = feed
        .refresh(
            &Snapshot::new(vec![second_graph]),
            &policy,
            &Profile::INITIAL,
            &mut host,
        )
        .unwrap();

    assert_eq!(outcome.head, None);
    assert_eq!(feed.rows(), vec![(key(&["x"]), 1)]);
}

#[test]
fn reused_support_id_moves_between_result_rows_without_stale_row() {
    let policy = reads(&[1], 0);
    let first = fact(1, 1, "alice", "likes", "x");
    let mut replacement = fact(1, 1, "alice", "likes", "z");
    // Deliberately reuse the support digest and index across distinct
    // assertion identities, matching the host's support identity contract.
    replacement.record = EnvelopeId::from_content_id(ContentId::new(
        HashProfile::AtlasChunkSha256Utf8,
        *first.record.content_id().digest(),
    ));

    let mut host = host();
    let mut feed = QueryFeed::new(&[9; 32], liked(), 1_000);
    feed.refresh(
        &Snapshot::new(vec![first]),
        &policy,
        &Profile::INITIAL,
        &mut host,
    )
    .unwrap();
    let outcome = feed
        .refresh(
            &Snapshot::new(vec![replacement]),
            &policy,
            &Profile::INITIAL,
            &mut host,
        )
        .unwrap();

    assert_eq!((outcome.asserted, outcome.withdrawn), (1, 1));
    assert_eq!(feed.rows(), vec![(key(&["z"]), 1)]);
}

proptest! {
    #[test]
    fn one_pattern_incremental_rows_match_full_evaluation(before in any::<u8>(), after in any::<u8>()) {
        let policy = reads(&[1], 0);
        let mut incremental_host = host();
        let mut incremental = QueryFeed::new(&[9; 32], liked(), 1_000);
        incremental
            .refresh(
                &Snapshot::new(liked_facts(before)),
                &policy,
                &Profile::INITIAL,
                &mut incremental_host,
            )
            .unwrap();
        incremental
            .refresh(
                &Snapshot::new(liked_facts(after)),
                &policy,
                &Profile::INITIAL,
                &mut incremental_host,
            )
            .unwrap();

        // The oracle is a fresh feed, which computes the complete query result
        // from the target snapshot without using incremental state.
        let mut oracle_host = host();
        let mut oracle = QueryFeed::new(&[9; 32], liked(), 1_000);
        oracle
            .refresh(
                &Snapshot::new(liked_facts(after)),
                &policy,
                &Profile::INITIAL,
                &mut oracle_host,
            )
            .unwrap();
        prop_assert_eq!(incremental.rows(), oracle.rows());
    }

    #[test]
    fn incremental_join_rows_match_full_evaluation(before in any::<u8>(), after in any::<u8>()) {
        let policy = reads(&[1], 0);
        let profile = Profile {
            row_ceiling: 1,
            ..Profile::INITIAL
        };
        let mut incremental_host = host();
        let mut incremental = QueryFeed::new(&[9; 32], friend_likes(), 1_000);
        incremental
            .refresh(
                &Snapshot::new(join_facts(before)),
                &policy,
                &profile,
                &mut incremental_host,
            )
            .unwrap();
        incremental
            .refresh(
                &Snapshot::new(join_facts(after)),
                &policy,
                &profile,
                &mut incremental_host,
            )
            .unwrap();

        // A fresh feed is the full-evaluation oracle for the target snapshot.
        let mut oracle_host = host();
        let mut oracle = QueryFeed::new(&[9; 32], friend_likes(), 1_000);
        oracle
            .refresh(
                &Snapshot::new(join_facts(after)),
                &policy,
                &profile,
                &mut oracle_host,
            )
            .unwrap();
        prop_assert_eq!(incremental.rows(), oracle.rows());
    }
}

#[test]
fn multi_pattern_refresh_spends_query_budget_only_on_affected_joins() {
    let policy = reads(&[1], 0);
    let mut initial: Vec<_> = (0u32..64)
        .map(|index| fact(1, index + 1, &format!("noise-{index}"), "knows", "nobody"))
        .collect();
    initial.push(fact(1, 65, "alice", "knows", "bea"));

    let mut host = host();
    let mut feed = QueryFeed::new(&[9; 32], friend_likes(), 1_000);
    feed.refresh(
        &Snapshot::new(initial.clone()),
        &policy,
        &Profile::INITIAL,
        &mut host,
    )
    .unwrap();

    initial.push(fact(1, 1_000, "bea", "likes", "tea"));
    let profile = Profile {
        max_steps: 2,
        ..Profile::INITIAL
    };
    let outcome = feed
        .refresh(&Snapshot::new(initial), &policy, &profile, &mut host)
        .unwrap();

    assert_eq!((outcome.asserted, outcome.withdrawn), (1, 0));
    assert_eq!(feed.rows(), vec![(key(&["alice", "tea"]), 1)]);
}

#[test]
fn changes_in_unreadable_graphs_never_reach_the_view() {
    let policy = reads(&[1], 0);
    let mut host = host();
    let mut feed = QueryFeed::new(&[9; 32], liked(), 1_000);
    feed.refresh(
        &Snapshot::new(base()),
        &policy,
        &Profile::INITIAL,
        &mut host,
    )
    .unwrap();
    let id = subscribe(&mut host, &feed);
    snapshot(&mut host, id);

    let mut facts = base();
    facts.push(fact(2, 7, "mallory", "likes", "secret"));
    let outcome = feed
        .refresh(&Snapshot::new(facts), &policy, &Profile::INITIAL, &mut host)
        .unwrap();
    assert_eq!(outcome.head, None);
    assert!(matches!(host.poll(id).unwrap(), SubEvent::Heartbeat { .. }));
}

#[test]
fn unreadable_join_assertions_never_reach_the_live_view() {
    let policy = reads(&[1], 0);
    let known = fact(1, 1, "alice", "knows", "bea");
    let mut host = host();
    let mut feed = QueryFeed::new(&[9; 32], friend_likes(), 1_000);
    feed.refresh(
        &Snapshot::new(vec![known.clone()]),
        &policy,
        &Profile::INITIAL,
        &mut host,
    )
    .unwrap();
    let id = subscribe(&mut host, &feed);
    snapshot(&mut host, id);

    let outcome = feed
        .refresh(
            &Snapshot::new(vec![known, fact(2, 2, "bea", "likes", "secret")]),
            &policy,
            &Profile::INITIAL,
            &mut host,
        )
        .unwrap();
    assert_eq!(outcome.head, None);
    assert!(matches!(host.poll(id).unwrap(), SubEvent::Heartbeat { .. }));
    assert_eq!(feed.rows(), [] as [(std::vec::Vec<u8>, usize); 0]);
}

#[test]
fn join_matches_are_one_hashed_support_each() {
    let policy = reads(&[1], 0);
    let facts = vec![
        fact(1, 1, "ann", "knows", "bea"),
        fact(1, 2, "ann", "knows", "cal"),
        fact(1, 3, "bea", "likes", "tea"),
        fact(1, 4, "cal", "likes", "tea"),
    ];
    let mut host = host();
    let mut feed = QueryFeed::new(&[9; 32], friend_likes(), 1_000);
    feed.refresh(
        &Snapshot::new(facts.clone()),
        &policy,
        &Profile::INITIAL,
        &mut host,
    )
    .unwrap();
    let id = subscribe(&mut host, &feed);
    let (rows, _) = snapshot(&mut host, id);
    // Ann reaches tea through bea and through cal: one row, two supports.
    assert_eq!(rows, vec![(vec!["ann".to_owned(), "tea".to_owned()], 2)]);

    let result = id_core::graph::query::run(
        &Query {
            limit: Some(10),
            ..friend_likes()
        },
        &Snapshot::new(facts.clone()),
        &policy,
        &Profile::INITIAL,
    )
    .unwrap();
    let supports: BTreeSet<_> = result.rows.iter().map(|r| support_of(&r.matched)).collect();
    assert_eq!(supports.len(), 2);
    let records: BTreeSet<[u8; 32]> = facts
        .iter()
        .map(|f| *f.record.content_id().digest())
        .collect();
    for support in &supports {
        assert_eq!(support.index, 0);
        assert!(!records.contains(&support.envelope));
    }

    // Cal stops liking tea: ann still reaches tea through bea.
    let fewer: Vec<_> = facts.into_iter().filter(|f| f.index != 4).collect();
    feed.refresh(&Snapshot::new(fewer), &policy, &Profile::INITIAL, &mut host)
        .unwrap();
    let got = ops(&mut host, id);
    assert!(matches!(got.as_slice(), [DeltaOp::Update { support, .. }] if support.len() == 1));
}

#[test]
fn an_authority_change_gap_resets_before_the_crossing_batch_is_read() {
    let mut host = host();
    let mut feed = QueryFeed::new(&[9; 32], liked(), 1_000);
    feed.refresh(
        &Snapshot::new(base()),
        &reads(&[1], 0),
        &Profile::INITIAL,
        &mut host,
    )
    .unwrap();
    let id = subscribe(&mut host, &feed);
    snapshot(&mut host, id);

    // The reader is granted graph 2: its rows arrive only through a fresh
    // snapshot under the new policy epoch, never as a delta.
    let mut facts = base();
    facts.push(fact(2, 7, "dan", "likes", "w"));
    let outcome = feed
        .refresh(
            &Snapshot::new(facts.clone()),
            &reads(&[1, 2], 1),
            &Profile::INITIAL,
            &mut host,
        )
        .unwrap();
    assert!(outcome.policy_reset);
    assert_eq!(outcome.asserted, 1);
    assert_eq!(
        host.poll(id).unwrap(),
        SubEvent::GapReset {
            reason: GapReason::PolicyEpoch
        }
    );
    host.resnapshot(id).unwrap();
    let (rows, reset) = snapshot(&mut host, id);
    assert!(reset);
    assert_eq!(rows.len(), 3);
    assert_eq!(host.head(&feed.vis_key()).policy_epoch, 1);

    // The same generation again is not a new authority change.
    let again = feed
        .refresh(
            &Snapshot::new(facts),
            &reads(&[1, 2], 1),
            &Profile::INITIAL,
            &mut host,
        )
        .unwrap();
    assert!(!again.policy_reset);
}

#[test]
fn views_are_separate_per_scope_and_per_query() {
    let policy = reads(&[1], 0);
    let mut host = host();
    let mut mine = QueryFeed::new(&[1; 32], liked(), 1_000);
    let mut theirs = QueryFeed::new(&[2; 32], liked(), 1_000);
    assert_ne!(mine.vis_key(), theirs.vis_key());
    assert_ne!(
        query_vis_key(&[1; 32], &liked()),
        query_vis_key(&[1; 32], &friend_likes())
    );
    assert_eq!(mine.vis_key(), query_vis_key(&[1; 32], &liked()));

    mine.refresh(
        &Snapshot::new(base()),
        &policy,
        &Profile::INITIAL,
        &mut host,
    )
    .unwrap();
    let id = subscribe(&mut host, &theirs);
    let (rows, _) = snapshot(&mut host, id);
    assert_eq!(rows.len(), 0);
    mine.refresh(
        &Snapshot::new(vec![]),
        &policy,
        &Profile::INITIAL,
        &mut host,
    )
    .unwrap();
    assert!(matches!(host.poll(id).unwrap(), SubEvent::Heartbeat { .. }));
    theirs
        .refresh(
            &Snapshot::new(base()),
            &policy,
            &Profile::INITIAL,
            &mut host,
        )
        .unwrap();
    // One op per support: x appears, gains its second support, then y.
    let got = ops(&mut host, id);
    assert!(matches!(
        got.as_slice(),
        [
            DeltaOp::Insert { .. },
            DeltaOp::Update { .. },
            DeltaOp::Insert { .. }
        ]
    ));
}

#[test]
fn an_oversized_result_commits_nothing() {
    let policy = reads(&[1], 0);
    let mut host = host();
    let mut feed = QueryFeed::new(&[9; 32], liked(), 2);
    let err = feed
        .refresh(
            &Snapshot::new(base()),
            &policy,
            &Profile::INITIAL,
            &mut host,
        )
        .unwrap_err();
    assert_eq!(err, FeedError::TooManyRows { limit: 2 });
    assert_eq!(err.class(), "too_many_rows");
    assert_eq!(host.head(&feed.vis_key()).log_seq, 0);
    assert_eq!(feed.rows().len(), 0);
}

#[test]
fn row_keys_round_trip_and_reject_truncation() {
    let values = vec![term("ann"), term(""), term("tea")];
    let encoded = row_key(&values).unwrap();
    assert_eq!(decode_row_key(&encoded).unwrap(), values);
    assert_eq!(decode_row_key(&[]).unwrap(), Vec::<Term>::new());
    // A cut inside the length prefix, or inside a term, is refused; only
    // cuts on term boundaries decode (to fewer terms).
    let first = row_key(&values[..1]).unwrap().len();
    for cut in (1..4).chain([first + 2, encoded.len() - 1]) {
        assert_eq!(
            decode_row_key(&encoded[..cut]),
            Err(FeedError::Encoding),
            "cut at {cut}"
        );
    }
    assert_eq!(decode_row_key(&encoded[..first]).unwrap(), values[..1]);
}

fn percentile_ms(samples: &[Duration], percentile: usize) -> f64 {
    let mut sorted = samples.to_vec();
    sorted.sort_unstable();
    let index = ((sorted.len() - 1) * percentile).div_ceil(100);
    sorted[index.min(sorted.len() - 1)].as_secs_f64() * 1_000.0
}

/// Cohort-shared fan-out profile for #21460's next slice. One
/// [`QueryFeed`] per visibility scope evaluates and commits once per
/// commit, and every subscriber of that scope receives the same delta
/// batch. This is the shared path the per-subscription profile in
/// `graph_subscription_live_deltas.rs` measured at 51.4 commits/s for
/// 1,000 subscribers.
///
/// Run explicitly with
/// `cargo test -p id-core --test graph_live_query_feed live_sub_cohort_fanout_profile -- --ignored --nocapture`
///
/// Oracle: **invariant** — subscribers only receive rows from the graph
/// their policy may read, and within one visibility cohort every
/// subscriber receives the same batch digest on every commit. The
/// elapsed time and p50/p95/p99 commit times are the measurement output.
#[test]
#[ignore = "manual GraphSub cohort fan-out profile; dispatch remotely or run under the laptop build lock"]
fn live_sub_cohort_fanout_profile() {
    const COMMITS: usize = 1_000;

    for subscriber_count in [100_usize, 1_000] {
        let policy_a = reads(&[1], 0);
        let policy_b = reads(&[2], 0);
        let profile = Profile::INITIAL;
        let mut host = LiveSubHost::new(HostConfig {
            store_epoch: 1,
            retention: 16,
            ring_cap: 8,
        });
        let mut feed_a = QueryFeed::new(&[1; 32], liked(), 1_000);
        let mut feed_b = QueryFeed::new(&[2; 32], liked(), 1_000);
        let initial = Snapshot::new(vec![
            fact(1, 1, "alice", "likes", "x0"),
            fact(2, 1, "bob", "likes", "y0"),
        ]);
        feed_a
            .refresh(&initial, &policy_a, &profile, &mut host)
            .unwrap();
        feed_b
            .refresh(&initial, &policy_b, &profile, &mut host)
            .unwrap();

        let mut subscribers = Vec::with_capacity(subscriber_count);
        for index in 0..subscriber_count {
            let feed = if index % 2 == 0 { &feed_a } else { &feed_b };
            let expected_prefix = if index % 2 == 0 { "x" } else { "y" };
            let id = host
                .register(Registration {
                    vis_key: feed.vis_key(),
                    initial_credits: 2,
                    resume: None,
                    page_rows: 1,
                })
                .unwrap();
            let SubEvent::SnapshotPage { rows, complete, .. } = host.poll(id).unwrap() else {
                panic!("registration must deliver a snapshot page");
            };
            assert!(complete, "one page is the whole snapshot");
            assert_eq!(rows.len(), 1, "only the authorized graph is visible");
            let values = decode_row_key(&rows[0].key).unwrap();
            assert!(
                text(&values[0]).starts_with(expected_prefix),
                "graph visibility crossed a subscriber boundary in the snapshot"
            );
            subscribers.push((id, index % 2 == 0, expected_prefix));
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
            // Two evaluations per commit, one per visibility key, no
            // matter how many subscribers are registered on each.
            feed_a
                .refresh(&snapshot, &policy_a, &profile, &mut host)
                .unwrap();
            feed_b
                .refresh(&snapshot, &policy_b, &profile, &mut host)
                .unwrap();
            let mut cohort_digests = [None, None];
            for (id, is_a, expected_prefix) in &subscribers {
                host.grant_credits(*id, 1).unwrap();
                let SubEvent::Delta { batch, .. } = host.poll(*id).unwrap() else {
                    panic!("each visible change yields one delta per subscriber");
                };
                for op in batch.ops.iter() {
                    let values = match op {
                        DeltaOp::Insert { key, .. }
                        | DeltaOp::Retract { key, .. }
                        | DeltaOp::Update { key, .. } => decode_row_key(key).unwrap(),
                    };
                    assert!(
                        text(&values[0]).starts_with(expected_prefix),
                        "graph visibility crossed a subscriber boundary in a delta"
                    );
                }
                let digest = batch.digest().unwrap();
                let digest_slot = &mut cohort_digests[if *is_a { 0 } else { 1 }];
                match digest_slot {
                    Some(expected) => assert_eq!(
                        *expected, digest,
                        "one cohort must share one batch per commit"
                    ),
                    None => *digest_slot = Some(digest),
                }
                delivered += 1;
            }
            assert_ne!(
                cohort_digests[0], cohort_digests[1],
                "two visibility keys must not share a batch"
            );
            commit_times.push(commit_start.elapsed());
        }
        let elapsed = start.elapsed();
        let commits_per_second = f64::from(u32::try_from(COMMITS).unwrap()) / elapsed.as_secs_f64();
        eprintln!(
            "GraphSub cohort fan-out: subscribers={subscriber_count} cohorts=2 commits={COMMITS} \
             evaluations={} delivered={delivered} elapsed_ms={:.3} \
             commits_per_second={commits_per_second:.1} commit_ms_p50={:.3} \
             commit_ms_p95={:.3} commit_ms_p99={:.3} cross_scope_leaks=0",
            2 * COMMITS,
            elapsed.as_secs_f64() * 1_000.0,
            percentile_ms(&commit_times, 50),
            percentile_ms(&commit_times, 95),
            percentile_ms(&commit_times, 99),
        );
        assert_eq!(delivered, subscriber_count * COMMITS);
    }
}

/// Oracle for the store-commit tests: a bare feed refreshed by hand
/// against `Snapshot::new(facts)` — the pre-driver wiring, which the
/// driver must reproduce exactly.
fn manual_feed(facts: &[StoredAssertion]) -> QueryFeed {
    let policy = reads(&[1], 0);
    let mut host = host();
    let mut feed = QueryFeed::new(&[9; 32], liked(), 1_000);
    feed.refresh(
        &Snapshot::new(facts.to_vec()),
        &policy,
        &Profile::INITIAL,
        &mut host,
    )
    .unwrap();
    feed
}

#[test]
fn store_commit_drives_registered_feeds() {
    let mut driver = FeedDriver::new();
    let vis = driver.register(
        QueryFeed::new(&[9; 32], liked(), 1_000),
        Box::new(reads(&[1], 0)),
        Profile::INITIAL,
    );
    assert_eq!(driver.feed_count(), 1);
    assert_eq!(driver.feed(&vis).unwrap().rows(), Vec::new());

    let mut host = host();
    let outcomes = driver.commit(&mut host, base(), Vec::new());
    assert_eq!(outcomes.len(), 1);
    let seeded = outcomes[0].as_ref().unwrap();
    assert_eq!((seeded.asserted, seeded.withdrawn), (3, 0));
    assert_eq!(driver.assertions().len(), 3);
    assert_eq!(
        driver.feed(&vis).unwrap().rows(),
        manual_feed(&base()).rows()
    );

    // A subscriber registering now snapshots the committed view.
    let id = host
        .register(Registration {
            vis_key: vis,
            initial_credits: 16,
            resume: None,
            page_rows: 100,
        })
        .unwrap();
    let (rows, reset) = snapshot(&mut host, id);
    assert!(!reset);
    assert_eq!(
        rows,
        vec![(vec!["x".to_owned()], 2), (vec!["y".to_owned()], 1)]
    );

    // The next store commit — bob's like withdrawn, carol likes z —
    // reaches the subscriber as deltas with no manual refresh anywhere.
    let outcomes = driver.commit(
        &mut host,
        vec![fact(1, 4, "carol", "likes", "z")],
        vec![
            fact(1, 2, "bob", "likes", "x"),
            fact(1, 3, "alice", "likes", "y"),
        ],
    );
    let outcome = outcomes[0].as_ref().unwrap();
    assert_eq!((outcome.asserted, outcome.withdrawn), (1, 2));
    let got = ops(&mut host, id);
    assert_eq!(got.len(), 3);
    assert!(
        matches!(&got[0], DeltaOp::Update { key: k, support, .. } if *k == key(&["x"]) && support.len() == 1)
    );
    assert!(matches!(&got[1], DeltaOp::Retract { key: k, .. } if *k == key(&["y"])));
    assert!(matches!(&got[2], DeltaOp::Insert { key: k, .. } if *k == key(&["z"])));
    let remaining = vec![
        fact(1, 1, "alice", "likes", "x"),
        fact(1, 4, "carol", "likes", "z"),
    ];
    assert_eq!(driver.assertions(), remaining.as_slice());
    assert_eq!(
        driver.feed(&vis).unwrap().rows(),
        manual_feed(&remaining).rows()
    );

    // Re-committing the identical batch changes nothing: the store
    // commit path is idempotent and no subscriber is woken.
    let outcomes = driver.commit(&mut host, remaining.clone(), Vec::new());
    let outcome = outcomes[0].as_ref().unwrap();
    assert_eq!(outcome.head, None);
    assert_eq!((outcome.asserted, outcome.withdrawn), (0, 0));
    assert!(matches!(host.poll(id).unwrap(), SubEvent::Heartbeat { .. }));
}

#[test]
fn store_commit_replaces_and_removes_by_assertion_identity() {
    let mut driver = FeedDriver::new();
    let vis = driver.register(
        QueryFeed::new(&[9; 32], liked(), 1_000),
        Box::new(reads(&[1], 0)),
        Profile::INITIAL,
    );
    let mut host = host();
    driver.commit(
        &mut host,
        vec![fact(1, 1, "alice", "likes", "x")],
        Vec::new(),
    );
    assert_eq!(driver.feed(&vis).unwrap().rows(), vec![(key(&["x"]), 1)]);

    // The same record slot (graph, record, index) committed with a new
    // triple replaces the stored assertion instead of adding a second.
    let outcomes = driver.commit(
        &mut host,
        vec![fact(1, 1, "alice", "likes", "z")],
        Vec::new(),
    );
    let outcome = outcomes[0].as_ref().unwrap();
    assert_eq!((outcome.asserted, outcome.withdrawn), (1, 1));
    assert_eq!(driver.assertions().len(), 1);
    assert_eq!(driver.feed(&vis).unwrap().rows(), vec![(key(&["z"]), 1)]);

    // A removal names the slot, not the triple: a removal carrying a
    // different triple for the same identity still removes it.
    let outcomes = driver.commit(
        &mut host,
        Vec::new(),
        vec![fact(1, 1, "mallory", "likes", "w")],
    );
    let outcome = outcomes[0].as_ref().unwrap();
    assert_eq!((outcome.asserted, outcome.withdrawn), (0, 1));
    assert_eq!(driver.assertions(), []);
    assert_eq!(driver.feed(&vis).unwrap().rows(), Vec::new());
}

#[test]
fn store_commit_failure_neither_blocks_peers_nor_rolls_back() {
    let mut driver = FeedDriver::new();
    // A feed capped at one row: the base set (two rows) refuses it.
    let capped = driver.register(
        QueryFeed::new(&[8; 32], liked(), 1),
        Box::new(reads(&[1], 0)),
        Profile::INITIAL,
    );
    let healthy = driver.register(
        QueryFeed::new(&[9; 32], liked(), 1_000),
        Box::new(reads(&[1], 0)),
        Profile::INITIAL,
    );
    let mut host = host();
    let outcomes = driver.commit(&mut host, base(), Vec::new());
    assert_eq!(outcomes.len(), 2);
    assert!(matches!(
        outcomes[0],
        Err(FeedError::TooManyRows { limit: 1 })
    ));
    assert_eq!(outcomes[1].as_ref().unwrap().asserted, 3);
    // The store commit stands: the failure is the capped feed's alone.
    assert_eq!(driver.assertions().len(), 3);
    assert_eq!(driver.feed(&capped).unwrap().rows(), Vec::new());
    assert_eq!(driver.feed(&healthy).unwrap().rows().len(), 2);

    // A later commit under the cap refreshes the failed feed from its
    // last good state — empty — so it lands exactly the surviving row.
    let outcomes = driver.commit(
        &mut host,
        Vec::new(),
        vec![
            fact(1, 2, "bob", "likes", "x"),
            fact(1, 3, "alice", "likes", "y"),
        ],
    );
    let outcome = outcomes[0].as_ref().unwrap();
    assert_eq!((outcome.asserted, outcome.withdrawn), (1, 0));
    assert_eq!(driver.feed(&capped).unwrap().rows(), vec![(key(&["x"]), 1)]);
}

proptest! {
    #[test]
    fn store_commit_rows_match_manual_refresh_oracle(
        first in any::<u8>(),
        second in any::<u8>(),
        third in any::<u8>(),
    ) {
        let mut driver = FeedDriver::new();
        let vis = driver.register(
            QueryFeed::new(&[9; 32], liked(), 1_000),
            Box::new(reads(&[1], 0)),
            Profile::INITIAL,
        );
        let mut host = host();
        let mut committed: Vec<StoredAssertion> = Vec::new();
        for mask in [first, second, third] {
            let next = liked_facts(mask);
            let added: Vec<_> = next.iter().filter(|f| !committed.contains(f)).cloned().collect();
            let removed: Vec<_> = committed.iter().filter(|f| !next.contains(f)).cloned().collect();
            let outcomes = driver.commit(&mut host, added, removed);
            prop_assert_eq!(outcomes.len(), 1);
            prop_assert!(outcomes[0].is_ok());
            committed = next;
            prop_assert_eq!(driver.assertions().len(), committed.len());
            prop_assert_eq!(
                driver.feed(&vis).unwrap().rows(),
                manual_feed(&committed).rows()
            );
        }
    }
}
