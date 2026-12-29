//! ABI.md drift audit (2026-12-26): pure safe Rust integration test suite for
//! `id_core::graph::reach` bounded transitive closure; defines no `extern "C"`,
//! `#[no_mangle]`, or `unsafe` FFI symbols and does not drift from
//! `pkgs/id/examples/roc-world/ABI.md`, `pkgs/id/examples/roc-web-wasm/ABI.md`,
//! or `pkgs/id/examples/roc-stdio/platform.roc`.
//!
//! Bounded transitive closure over a graph snapshot (#21524).

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::many_single_char_names,
    clippy::match_wildcard_for_single_variants
)]

use std::collections::BTreeSet;

use id_core::graph::query::{DisclosureProfile, GraphReadPolicy, Snapshot, StoredAssertion};
use id_core::graph::reach::{Reach, ReachDirection, ReachError, ReachLimits, ReachQuery, reach};
use id_core::graph::term::{Term, Triple};
use id_core::id_shape::{ContentId, HashProfile};
use id_core::signed_envelope::{EnvelopeId, LogicalGraphId};

struct Reads(BTreeSet<u8>, DisclosureProfile);
impl GraphReadPolicy for Reads {
    fn may_read(&self, graph: &LogicalGraphId) -> bool {
        self.0.contains(&graph.as_bytes()[0])
    }
    fn disclosure_profile(&self) -> DisclosureProfile {
        self.1
    }
}

fn reads(graphs: &[u8]) -> Reads {
    Reads(
        graphs.iter().copied().collect(),
        DisclosureProfile::DiscloseUnauthorized,
    )
}

const fn graph(n: u8) -> LogicalGraphId {
    LogicalGraphId::new([n; 32])
}

fn t(s: &str) -> Term {
    Term::Typed {
        type_tag: 1,
        bytes: s.as_bytes().to_vec(),
    }
}

fn edge(g: u8, n: u32, s: &str, p: &str, o: &str) -> StoredAssertion {
    StoredAssertion {
        record: EnvelopeId::from_content_id(
            ContentId::of_bytes(
                HashProfile::RawBlake3_256,
                &[&[g][..], &n.to_be_bytes()].concat(),
            )
            .unwrap(),
        ),
        index: 0,
        graph: graph(g),
        triple: Triple {
            subject: t(s),
            predicate: t(p),
            object: t(o),
        },
        source_record: None,
    }
}

fn ask(start: &str, direction: ReachDirection, max_hops: Option<u32>) -> ReachQuery {
    ReachQuery {
        start: t(start),
        predicate: t("succeeds"),
        graph: None,
        direction,
        max_hops,
    }
}

fn nodes(found: &Reach) -> Vec<(String, u32)> {
    found
        .reached
        .iter()
        .map(|r| match &r.node {
            Term::Typed { bytes, .. } => (String::from_utf8(bytes.clone()).unwrap(), r.hops),
            other => panic!("unexpected term {other:?}"),
        })
        .collect()
}

fn chain() -> Vec<StoredAssertion> {
    vec![
        edge(1, 1, "a", "succeeds", "b"),
        edge(1, 2, "b", "succeeds", "c"),
        edge(1, 3, "c", "succeeds", "d"),
        edge(1, 4, "a", "label", "z"),
    ]
}

#[test]
fn chains_close_forward_and_backward_and_stop_at_the_hop_bound() {
    let snapshot = Snapshot::new(chain());
    let policy = reads(&[1]);
    let limits = ReachLimits::INITIAL;

    let all = reach(
        &ask("a", ReachDirection::Forward, None),
        &snapshot,
        &policy,
        &limits,
    )
    .unwrap();
    assert_eq!(
        nodes(&all),
        [("b".into(), 1), ("c".into(), 2), ("d".into(), 3)]
    );
    assert!(all.closed);
    // a reads two candidates (one is a label), b and c one each, d none.
    assert_eq!(all.cost.scanned, 4);
    assert_eq!(all.cost.returned, 3);
    assert_eq!(all.snapshot, snapshot.visible_frontier(&policy));
    assert_eq!(all.reached[0].via.record, chain()[0].record);

    let two = reach(
        &ask("a", ReachDirection::Forward, Some(2)),
        &snapshot,
        &policy,
        &limits,
    )
    .unwrap();
    assert_eq!(nodes(&two), [("b".into(), 1), ("c".into(), 2)]);
    assert!(!two.closed);

    let back = reach(
        &ask("d", ReachDirection::Backward, None),
        &snapshot,
        &policy,
        &limits,
    )
    .unwrap();
    assert_eq!(
        nodes(&back),
        [("c".into(), 1), ("b".into(), 2), ("a".into(), 3)]
    );
    assert!(back.closed);

    // The closure is exhausted at exactly the bound: closed only once a
    // further hop finds nothing left to expand.
    let three = reach(
        &ask("a", ReachDirection::Forward, Some(3)),
        &snapshot,
        &policy,
        &limits,
    )
    .unwrap();
    assert_eq!(three.reached.len(), 3);
    assert!(!three.closed);
    let four = reach(
        &ask("a", ReachDirection::Forward, Some(4)),
        &snapshot,
        &policy,
        &limits,
    )
    .unwrap();
    assert!(four.closed);
}

#[test]
fn cycles_and_diamonds_derive_each_node_once_at_its_fewest_hops() {
    let snapshot = Snapshot::new(vec![
        edge(1, 1, "a", "succeeds", "b"),
        edge(1, 2, "a", "succeeds", "c"),
        edge(1, 3, "b", "succeeds", "d"),
        edge(1, 4, "c", "succeeds", "d"),
        edge(1, 5, "d", "succeeds", "a"),
        edge(1, 6, "d", "succeeds", "e"),
    ]);
    let found = reach(
        &ask("a", ReachDirection::Forward, None),
        &snapshot,
        &reads(&[1]),
        &ReachLimits::INITIAL,
    )
    .unwrap();
    // The start is never reported, even though d leads back to it.
    assert_eq!(
        nodes(&found),
        [
            ("b".into(), 1),
            ("c".into(), 1),
            ("d".into(), 2),
            ("e".into(), 3)
        ]
    );
    assert!(found.closed);
    // d was first derived from b, the earlier of its two parents.
    let b_to_d = edge(1, 3, "b", "succeeds", "d").record;
    assert_eq!(found.reached[2].via.record, b_to_d);
}

#[test]
fn hidden_graphs_change_nothing_and_named_hidden_graphs_follow_the_profile() {
    let visible = chain();
    let mut with_hidden = visible.clone();
    // A hidden shortcut a -> d, a hidden extension d -> x, and noise.
    with_hidden.push(edge(2, 10, "a", "succeeds", "d"));
    with_hidden.push(edge(2, 11, "d", "succeeds", "x"));
    for n in 0..20 {
        with_hidden.push(edge(3, 100 + n, "a", "succeeds", &format!("h{n}")));
    }
    let policy = reads(&[1]);
    let limits = ReachLimits::INITIAL;
    for direction in [ReachDirection::Forward, ReachDirection::Backward] {
        let q = ask(
            if direction == ReachDirection::Forward {
                "a"
            } else {
                "d"
            },
            direction,
            None,
        );
        let plain = reach(&q, &Snapshot::new(visible.clone()), &policy, &limits).unwrap();
        let hidden = reach(&q, &Snapshot::new(with_hidden.clone()), &policy, &limits).unwrap();
        assert_eq!(plain, hidden);
    }

    let snapshot = Snapshot::new(with_hidden);
    let mut named = ask("a", ReachDirection::Forward, None);
    named.graph = Some(graph(2));
    assert_eq!(
        reach(&named, &snapshot, &policy, &limits),
        Err(ReachError::UnauthorizedGraph)
    );
    let low = Reads(BTreeSet::from([1]), DisclosureProfile::LowDisclosure);
    let empty = reach(&named, &snapshot, &low, &limits).unwrap();
    assert_eq!(empty.reached, Vec::new());
    assert!(empty.closed);
    assert_eq!(empty.cost.scanned, 0);
    // A named graph that does not exist reads the same under LowDisclosure.
    named.graph = Some(graph(9));
    assert_eq!(reach(&named, &snapshot, &low, &limits).unwrap(), empty);

    // A readable named graph restricts edges to it.
    let both = reads(&[1, 2]);
    named.graph = Some(graph(2));
    let only_two = reach(&named, &snapshot, &both, &limits).unwrap();
    assert_eq!(nodes(&only_two), [("d".into(), 1), ("x".into(), 2)]);
}

#[test]
fn ceilings_refuse_instead_of_returning_partial_closures() {
    let snapshot = Snapshot::new(chain());
    let policy = reads(&[1]);
    let q = ask("a", ReachDirection::Forward, None);
    let tight = |max_derived, max_steps| ReachLimits {
        max_hops: 8,
        max_derived,
        max_steps,
    };

    assert_eq!(
        reach(&q, &snapshot, &policy, &tight(2, 100)),
        Err(ReachError::DerivedExceeded { derived: 3 })
    );
    assert!(reach(&q, &snapshot, &policy, &tight(3, 100)).is_ok());
    assert_eq!(
        reach(&q, &snapshot, &policy, &tight(100, 3)),
        Err(ReachError::BudgetExceeded { scanned: 4 })
    );
    assert!(reach(&q, &snapshot, &policy, &tight(100, 4)).is_ok());

    for hops in [0, 9] {
        let err = reach(
            &ask("a", ReachDirection::Forward, Some(hops)),
            &snapshot,
            &policy,
            &tight(100, 100),
        )
        .unwrap_err();
        assert_eq!(err.class(), "invalid_request");
    }
    assert_eq!(ReachError::UnauthorizedGraph.class(), "unauthorized_graph");
    assert_eq!(
        ReachError::DerivedExceeded { derived: 1 }.class(),
        "derived_exceeded"
    );
    assert_eq!(
        ReachError::BudgetExceeded { scanned: 1 }.class(),
        "budget_exceeded"
    );
    assert!(
        ReachError::BudgetExceeded { scanned: 7 }
            .to_string()
            .contains("7 steps")
    );
}
