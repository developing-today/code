//! Capability-masked `GraphAcceleratorPort` reference implementation (#21500).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeSet;
use std::sync::atomic::{AtomicU64, Ordering};

use id_core::graph::accelerator::{
    AccelError, GraphAcceleratorPort, MaskedMatrix, ReferenceAccelerator, VisibilityScope,
};
use id_core::graph::query::{DisclosureProfile, GraphReadPolicy, Snapshot, StoredAssertion};
use id_core::graph::term::{Term, Triple};
use id_core::id_shape::{ContentId, HashProfile};
use id_core::signed_envelope::{EnvelopeId, LogicalGraphId};

struct Policy {
    readable: BTreeSet<u8>,
    epoch: AtomicU64,
}

impl Policy {
    fn new(readable: &[u8], epoch: u64) -> Self {
        Self {
            readable: readable.iter().copied().collect(),
            epoch: AtomicU64::new(epoch),
        }
    }
}

impl GraphReadPolicy for Policy {
    fn may_read(&self, graph: &LogicalGraphId) -> bool {
        self.readable.contains(&graph.as_bytes()[0])
    }
    fn authority_generation(&self) -> u64 {
        self.epoch.load(Ordering::SeqCst)
    }
    fn disclosure_profile(&self) -> DisclosureProfile {
        DisclosureProfile::DiscloseUnauthorized
    }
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

fn assertion(graph_id: u8, record: u8, subject: &str, object: &str) -> StoredAssertion {
    StoredAssertion {
        record: EnvelopeId::from_content_id(
            ContentId::of_bytes(
                HashProfile::RawBlake3_256,
                &[&[graph_id][..], &u32::from(record).to_be_bytes()].concat(),
            )
            .unwrap(),
        ),
        index: 0,
        graph: graph(graph_id),
        triple: Triple {
            subject: t(subject),
            predicate: t("edge"),
            object: t(object),
        },
        source_record: None,
    }
}

/// a -> b -> c in readable graph 1; b -> secret in unreadable graph 2.
fn snapshot() -> Snapshot {
    Snapshot::new(vec![
        assertion(1, 1, "a", "b"),
        assertion(1, 2, "b", "c"),
        assertion(2, 3, "b", "secret"),
        assertion(2, 4, "secret", "a"),
    ])
}

fn scope() -> VisibilityScope {
    VisibilityScope::new([graph(1), graph(2)])
}

#[test]
fn masking_happens_before_any_algorithm_runs() {
    let policy = Policy::new(&[1], 7);
    let snap = snapshot();
    let matrix = MaskedMatrix::build(&snap, &policy, &scope());
    assert_eq!(matrix.edge_count(), 2);
    assert_eq!(matrix.policy_epoch(), 7);
    let port = ReferenceAccelerator;
    // The unreadable b -> secret edge cannot make `secret` reachable,
    // and the secret -> a cycle cannot feed rank back into a.
    let reached = port
        .reachable(&matrix, &snap, &policy, &t("a"), 10)
        .unwrap();
    assert_eq!(reached, vec![t("a"), t("b"), t("c")]);
    let degrees = port.degrees(&matrix, &snap, &policy).unwrap();
    let b = degrees.iter().find(|(term, _)| *term == t("b")).unwrap();
    assert_eq!(b.1.out_degree, 1);
    assert!(degrees.iter().all(|(term, _)| *term != t("secret")));
    let ranks = port.page_rank(&matrix, &snap, &policy, 50).unwrap();
    let total: f64 = ranks.iter().map(|(_, r)| r).sum();
    assert!((total - 1.0).abs() < 1e-9);
    assert!(ranks.iter().all(|(term, _)| *term != t("secret")));
}

#[test]
fn a_readable_graph_outside_the_scope_is_masked_too() {
    let policy = Policy::new(&[1, 2], 0);
    let snap = snapshot();
    let matrix = MaskedMatrix::build(&snap, &policy, &VisibilityScope::new([graph(1)]));
    assert_eq!(matrix.edge_count(), 2);
}

#[test]
fn a_policy_epoch_change_refuses_the_stale_mask() {
    let policy = Policy::new(&[1], 7);
    let snap = snapshot();
    let matrix = MaskedMatrix::build(&snap, &policy, &scope());
    policy.epoch.store(8, Ordering::SeqCst);
    let port = ReferenceAccelerator;
    assert_eq!(
        port.degrees(&matrix, &snap, &policy).unwrap_err(),
        AccelError::StaleMask
    );
}

#[test]
fn a_new_snapshot_refuses_the_stale_mask() {
    let policy = Policy::new(&[1], 7);
    let snap = snapshot();
    let matrix = MaskedMatrix::build(&snap, &policy, &scope());
    let mut assertions = vec![
        assertion(1, 1, "a", "b"),
        assertion(1, 2, "b", "c"),
        assertion(1, 5, "c", "a"),
    ];
    let bigger = Snapshot::new(std::mem::take(&mut assertions));
    let port = ReferenceAccelerator;
    assert_eq!(
        port.page_rank(&matrix, &bigger, &policy, 10).unwrap_err(),
        AccelError::StaleMask
    );
}

#[test]
fn bounds_and_unknown_nodes_are_refused() {
    let policy = Policy::new(&[1], 0);
    let snap = snapshot();
    let matrix = MaskedMatrix::build(&snap, &policy, &scope());
    let port = ReferenceAccelerator;
    assert_eq!(
        port.reachable(&matrix, &snap, &policy, &t("a"), 0)
            .unwrap_err()
            .class(),
        "limit_exceeded"
    );
    assert_eq!(
        port.reachable(&matrix, &snap, &policy, &t("nope"), 3)
            .unwrap_err(),
        AccelError::UnknownNode
    );
    assert_eq!(
        port.page_rank(&matrix, &snap, &policy, 0)
            .unwrap_err()
            .class(),
        "limit_exceeded"
    );
    assert_eq!(
        port.page_rank(&matrix, &snap, &policy, 101)
            .unwrap_err()
            .class(),
        "limit_exceeded"
    );
}

#[test]
fn page_rank_ranks_the_hub_above_the_leaf() {
    let policy = Policy::new(&[1], 0);
    let snap = Snapshot::new(vec![
        assertion(1, 1, "a", "hub"),
        assertion(1, 2, "b", "hub"),
        assertion(1, 3, "c", "hub"),
        assertion(1, 4, "hub", "a"),
    ]);
    let matrix = MaskedMatrix::build(&snap, &policy, &scope());
    let ranks = ReferenceAccelerator
        .page_rank(&matrix, &snap, &policy, 100)
        .unwrap();
    let rank_of = |name: &str| ranks.iter().find(|(term, _)| *term == t(name)).unwrap().1;
    // Three sources point at the hub and only the hub points back at
    // `a`, so the hub accumulates strictly more rank than any source.
    assert!(rank_of("hub") > rank_of("a"));
    assert!(rank_of("hub") > rank_of("b"));
}
