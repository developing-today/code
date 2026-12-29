//! Spec-derived test table for `id_core::graph::reach` (#20793, #20785).
//!
//! Covers initial recursion ceilings, error classes, invalid hop bounds,
//! forward and backward transitive closure with cycle safety, hop truncation
//! (`closed == false`), disclosure profiles, and derived/step ceilings.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::graph::query::{DisclosureProfile, GraphReadPolicy, Snapshot, StoredAssertion};
use id_core::graph::reach::{ReachDirection, ReachError, ReachLimits, ReachQuery, reach};
use id_core::graph::term::{Term, Triple};
use id_core::id_shape::{ContentId, HashProfile};
use id_core::signed_envelope::{EnvelopeId, LogicalGraphId};

struct FixedPolicy {
    allowed: Vec<LogicalGraphId>,
    disclosure: DisclosureProfile,
}

impl GraphReadPolicy for FixedPolicy {
    fn may_read(&self, graph: &LogicalGraphId) -> bool {
        self.allowed.contains(graph)
    }

    fn disclosure_profile(&self) -> DisclosureProfile {
        self.disclosure
    }
}

fn graph(seed: u8) -> LogicalGraphId {
    LogicalGraphId::new([seed; 32])
}

fn env_id(seed: u8) -> EnvelopeId {
    EnvelopeId::from_content_id(ContentId::new(HashProfile::RawBlake3_256, [seed; 32]))
}

fn node(name: &str) -> Term {
    Term::Typed {
        type_tag: 1,
        bytes: name.as_bytes().to_vec(),
    }
}

fn pred(name: &str) -> Term {
    Term::Typed {
        type_tag: 2,
        bytes: name.as_bytes().to_vec(),
    }
}

fn edge(rec: u8, idx: u32, g: LogicalGraphId, s: &str, p: &str, o: &str) -> StoredAssertion {
    StoredAssertion {
        record: env_id(rec),
        index: idx,
        graph: g,
        triple: Triple {
            subject: node(s),
            predicate: pred(p),
            object: node(o),
        },
        source_record: None,
    }
}

#[test]
fn reach_limits_initial_and_error_class_table() {
    assert_eq!(
        ReachLimits::INITIAL,
        ReachLimits {
            max_hops: 32,
            max_derived: 10_000,
            max_steps: 1_000_000,
        }
    );
    let cases: [(ReachError, &str); 4] = [
        (ReachError::InvalidRequest("zero"), "invalid_request"),
        (ReachError::UnauthorizedGraph, "unauthorized_graph"),
        (
            ReachError::DerivedExceeded { derived: 5 },
            "derived_exceeded",
        ),
        (ReachError::BudgetExceeded { scanned: 9 }, "budget_exceeded"),
    ];
    for (err, expected) in cases {
        assert_eq!(err.class(), expected);
        assert!(!err.to_string().is_empty());
    }
}

#[test]
fn reach_invalid_hop_bounds_table() {
    let g1 = graph(1);
    let snap = Snapshot::new(vec![edge(1, 0, g1, "a", "next", "b")]);
    let policy = FixedPolicy {
        allowed: vec![g1],
        disclosure: DisclosureProfile::DiscloseUnauthorized,
    };
    let limits = ReachLimits {
        max_hops: 4,
        max_derived: 100,
        max_steps: 1_000,
    };
    for bad_hops in [0_u32, 5_u32, u32::MAX] {
        let q = ReachQuery {
            start: node("a"),
            predicate: pred("next"),
            graph: Some(g1),
            direction: ReachDirection::Forward,
            max_hops: Some(bad_hops),
        };
        assert!(matches!(
            reach(&q, &snap, &policy, &limits),
            Err(ReachError::InvalidRequest(_))
        ));
    }
}

#[test]
fn reach_forward_and_backward_closure_handles_cycles_and_filters_predicate() {
    let g1 = graph(1);
    let snap = Snapshot::new(vec![
        edge(1, 0, g1, "a", "next", "b"),
        edge(1, 1, g1, "b", "next", "c"),
        edge(1, 2, g1, "c", "next", "d"),
        edge(1, 3, g1, "c", "next", "a"),
        edge(1, 4, g1, "a", "other", "z"),
    ]);
    let policy = FixedPolicy {
        allowed: vec![g1],
        disclosure: DisclosureProfile::DiscloseUnauthorized,
    };

    let fwd = reach(
        &ReachQuery {
            start: node("a"),
            predicate: pred("next"),
            graph: Some(g1),
            direction: ReachDirection::Forward,
            max_hops: Some(8),
        },
        &snap,
        &policy,
        &ReachLimits::INITIAL,
    )
    .unwrap();
    assert!(fwd.closed);
    assert_eq!(fwd.cost.returned, 3);
    let fwd_pairs: Vec<(Term, u32)> = fwd
        .reached
        .iter()
        .map(|r| (r.node.clone(), r.hops))
        .collect();
    assert_eq!(
        fwd_pairs,
        vec![(node("b"), 1), (node("c"), 2), (node("d"), 3)]
    );

    let bwd = reach(
        &ReachQuery {
            start: node("d"),
            predicate: pred("next"),
            graph: Some(g1),
            direction: ReachDirection::Backward,
            max_hops: None,
        },
        &snap,
        &policy,
        &ReachLimits::INITIAL,
    )
    .unwrap();
    assert!(bwd.closed);
    let bwd_pairs: Vec<(Term, u32)> = bwd
        .reached
        .iter()
        .map(|r| (r.node.clone(), r.hops))
        .collect();
    assert_eq!(
        bwd_pairs,
        vec![(node("c"), 1), (node("b"), 2), (node("a"), 3)]
    );
}

#[test]
fn reach_hop_truncation_marks_closed_false() {
    let g1 = graph(1);
    let snap = Snapshot::new(vec![
        edge(1, 0, g1, "a", "next", "b"),
        edge(1, 1, g1, "b", "next", "c"),
        edge(1, 2, g1, "c", "next", "d"),
    ]);
    let policy = FixedPolicy {
        allowed: vec![g1],
        disclosure: DisclosureProfile::DiscloseUnauthorized,
    };

    let res = reach(
        &ReachQuery {
            start: node("a"),
            predicate: pred("next"),
            graph: Some(g1),
            direction: ReachDirection::Forward,
            max_hops: Some(2),
        },
        &snap,
        &policy,
        &ReachLimits::INITIAL,
    )
    .unwrap();
    assert!(!res.closed);
    let nodes: Vec<Term> = res.reached.into_iter().map(|r| r.node).collect();
    assert_eq!(nodes, vec![node("b"), node("c")]);
}

#[test]
fn reach_disclosure_profiles_and_unreadable_graph_isolation() {
    let g_ok = graph(10);
    let g_denied = graph(20);
    let snap = Snapshot::new(vec![
        edge(1, 0, g_ok, "a", "next", "b"),
        edge(2, 0, g_denied, "b", "next", "secret"),
    ]);

    let named_denied = ReachQuery {
        start: node("b"),
        predicate: pred("next"),
        graph: Some(g_denied),
        direction: ReachDirection::Forward,
        max_hops: Some(4),
    };
    let disclose = FixedPolicy {
        allowed: vec![g_ok],
        disclosure: DisclosureProfile::DiscloseUnauthorized,
    };
    assert_eq!(
        reach(&named_denied, &snap, &disclose, &ReachLimits::INITIAL).unwrap_err(),
        ReachError::UnauthorizedGraph
    );

    let low = FixedPolicy {
        allowed: vec![g_ok],
        disclosure: DisclosureProfile::LowDisclosure,
    };
    let low_res = reach(&named_denied, &snap, &low, &ReachLimits::INITIAL).unwrap();
    assert!(low_res.reached.is_empty());
    assert!(low_res.closed);
    assert_eq!(low_res.cost.scanned, 0);

    let wildcard_graph = ReachQuery {
        start: node("a"),
        predicate: pred("next"),
        graph: None,
        direction: ReachDirection::Forward,
        max_hops: Some(4),
    };
    let visible = reach(&wildcard_graph, &snap, &disclose, &ReachLimits::INITIAL).unwrap();
    assert_eq!(visible.reached.len(), 1);
    assert_eq!(visible.reached[0].node, node("b"));
}

#[test]
fn reach_derived_and_step_ceiling_enforcement() {
    let g1 = graph(1);
    let snap = Snapshot::new(vec![
        edge(1, 0, g1, "a", "next", "b"),
        edge(1, 1, g1, "a", "next", "c"),
    ]);
    let policy = FixedPolicy {
        allowed: vec![g1],
        disclosure: DisclosureProfile::DiscloseUnauthorized,
    };
    let q = ReachQuery {
        start: node("a"),
        predicate: pred("next"),
        graph: Some(g1),
        direction: ReachDirection::Forward,
        max_hops: Some(4),
    };

    let derived_cap = ReachLimits {
        max_hops: 4,
        max_derived: 1,
        max_steps: 100,
    };
    assert_eq!(
        reach(&q, &snap, &policy, &derived_cap).unwrap_err(),
        ReachError::DerivedExceeded { derived: 2 }
    );

    let step_cap = ReachLimits {
        max_hops: 4,
        max_derived: 100,
        max_steps: 1,
    };
    assert_eq!(
        reach(&q, &snap, &policy, &step_cap).unwrap_err(),
        ReachError::BudgetExceeded { scanned: 2 }
    );
}
