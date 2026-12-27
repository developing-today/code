//! Defensive offline-replay verification tests for `id_core::graph::accelerator`.
//!
//! Covers pre-algorithm edge masking across `GraphReadPolicy` and
//! `VisibilityScope`, staleness binding across both `authority_generation`
//! (policy epoch) and snapshot `visible_frontier` changes, bounded reachability
//! and unknown-node rejection, `PageRank` iteration ceilings and rank-mass
//! conservation, and empty-matrix behavior.
//!
//! Refs #21500.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::HashSet;

use id_core::graph::accelerator::{
    AccelError, Degree, GraphAcceleratorPort, MAX_PAGERANK_ITERATIONS, MaskedMatrix,
    ReferenceAccelerator, VisibilityScope,
};
use id_core::graph::query::{GraphReadPolicy, Snapshot, StoredAssertion};
use id_core::graph::term::{Term, Triple};
use id_core::id_shape::{ContentId, HashProfile};
use id_core::signed_envelope::{EnvelopeId, LogicalGraphId};

struct StaticPolicy {
    readable: HashSet<LogicalGraphId>,
    generation: u64,
}

impl GraphReadPolicy for StaticPolicy {
    fn may_read(&self, graph: &LogicalGraphId) -> bool {
        self.readable.contains(graph)
    }

    fn authority_generation(&self) -> u64 {
        self.generation
    }
}

fn graph(byte: u8) -> LogicalGraphId {
    LogicalGraphId::new([byte; 32])
}

fn term(label: &str) -> Term {
    Term::Typed {
        type_tag: 1,
        bytes: label.as_bytes().to_vec(),
    }
}

fn edge(g: LogicalGraphId, idx: u32, s: &str, o: &str) -> StoredAssertion {
    StoredAssertion {
        record: EnvelopeId::from_content_id(ContentId::new(
            HashProfile::RawBlake3_256,
            [u8::try_from(idx).unwrap(); 32],
        )),
        index: idx,
        graph: g,
        triple: Triple {
            subject: term(s),
            predicate: term("links"),
            object: term(o),
        },
        source_record: None,
    }
}

#[test]
fn pre_algorithm_masking_excludes_unreadable_and_out_of_scope_edges() {
    let g_allowed = graph(1);
    let g_unreadable = graph(2);
    let g_out_of_scope = graph(3);

    // Allowed graph has a -> b; unreadable graph has b -> secret; out-of-scope has b -> outside.
    let snapshot = Snapshot::new(vec![
        edge(g_allowed, 1, "a", "b"),
        edge(g_unreadable, 2, "b", "secret"),
        edge(g_out_of_scope, 3, "b", "outside"),
    ]);
    let policy = StaticPolicy {
        readable: HashSet::from([g_allowed, g_out_of_scope]),
        generation: 1,
    };
    let scope = VisibilityScope::new([g_allowed, g_unreadable]);

    let matrix = MaskedMatrix::build(&snapshot, &policy, &scope);
    assert_eq!(matrix.edge_count(), 1);
    assert_eq!(matrix.nodes().len(), 2);
    assert_eq!(matrix.policy_epoch(), 1);
    assert_eq!(matrix.frontier(), snapshot.visible_frontier(&policy));

    let accel = ReferenceAccelerator;
    let reached = accel
        .reachable(&matrix, &snapshot, &policy, &term("a"), 4)
        .expect("reachable on fresh mask");
    assert_eq!(reached, vec![term("a"), term("b")]);
}

#[test]
fn policy_epoch_bump_invalidates_cached_mask_across_all_analytics() {
    let g = graph(1);
    let snapshot = Snapshot::new(vec![edge(g, 1, "a", "b")]);
    let policy_v1 = StaticPolicy {
        readable: HashSet::from([g]),
        generation: 1,
    };
    let scope = VisibilityScope::new([g]);
    let matrix = MaskedMatrix::build(&snapshot, &policy_v1, &scope);

    let policy_v2 = StaticPolicy {
        readable: HashSet::from([g]),
        generation: 2,
    };
    let accel = ReferenceAccelerator;

    assert_eq!(
        accel.degrees(&matrix, &snapshot, &policy_v2),
        Err(AccelError::StaleMask)
    );
    assert_eq!(
        accel.reachable(&matrix, &snapshot, &policy_v2, &term("a"), 1),
        Err(AccelError::StaleMask)
    );
    assert_eq!(
        accel.page_rank(&matrix, &snapshot, &policy_v2, 5),
        Err(AccelError::StaleMask)
    );
    assert_eq!(AccelError::StaleMask.class(), "stale_mask");
}

#[test]
fn snapshot_frontier_change_invalidates_cached_mask_with_same_policy_epoch() {
    let g = graph(1);
    let snap1 = Snapshot::new(vec![edge(g, 1, "a", "b")]);
    let snap2 = Snapshot::new(vec![edge(g, 1, "a", "b"), edge(g, 2, "b", "c")]);
    let policy = StaticPolicy {
        readable: HashSet::from([g]),
        generation: 7,
    };
    let scope = VisibilityScope::new([g]);
    let matrix = MaskedMatrix::build(&snap1, &policy, &scope);

    let accel = ReferenceAccelerator;
    assert!(accel.degrees(&matrix, &snap1, &policy).is_ok());
    assert_eq!(
        accel.degrees(&matrix, &snap2, &policy),
        Err(AccelError::StaleMask)
    );
}

#[test]
fn reachable_enforces_hop_bound_and_rejects_zero_hops_or_unknown_nodes() {
    let g = graph(1);
    let snapshot = Snapshot::new(vec![
        edge(g, 1, "n1", "n2"),
        edge(g, 2, "n2", "n3"),
        edge(g, 3, "n3", "n4"),
    ]);
    let policy = StaticPolicy {
        readable: HashSet::from([g]),
        generation: 1,
    };
    let scope = VisibilityScope::new([g]);
    let matrix = MaskedMatrix::build(&snapshot, &policy, &scope);
    let accel = ReferenceAccelerator;

    assert_eq!(
        accel.reachable(&matrix, &snapshot, &policy, &term("n1"), 0),
        Err(AccelError::LimitExceeded("max_hops must be at least 1"))
    );
    assert_eq!(
        accel.reachable(&matrix, &snapshot, &policy, &term("missing"), 2),
        Err(AccelError::UnknownNode)
    );
    assert_eq!(AccelError::UnknownNode.class(), "unknown_node");

    let hop1 = accel
        .reachable(&matrix, &snapshot, &policy, &term("n1"), 1)
        .expect("1-hop reachability");
    assert_eq!(hop1, vec![term("n1"), term("n2")]);

    let hop2 = accel
        .reachable(&matrix, &snapshot, &policy, &term("n1"), 2)
        .expect("2-hop reachability");
    assert_eq!(hop2, vec![term("n1"), term("n2"), term("n3")]);
}

#[test]
fn pagerank_enforces_iteration_bounds_and_conserves_rank_mass() {
    let g = graph(1);
    // Include a dangling node ("sink") to exercise dangling mass redistribution.
    let snapshot = Snapshot::new(vec![edge(g, 1, "hub", "sink"), edge(g, 2, "other", "hub")]);
    let policy = StaticPolicy {
        readable: HashSet::from([g]),
        generation: 1,
    };
    let scope = VisibilityScope::new([g]);
    let matrix = MaskedMatrix::build(&snapshot, &policy, &scope);
    let accel = ReferenceAccelerator;

    assert!(matches!(
        accel.page_rank(&matrix, &snapshot, &policy, 0),
        Err(AccelError::LimitExceeded(_))
    ));
    assert!(matches!(
        accel.page_rank(&matrix, &snapshot, &policy, MAX_PAGERANK_ITERATIONS + 1),
        Err(AccelError::LimitExceeded(_))
    ));

    let ranks = accel
        .page_rank(&matrix, &snapshot, &policy, MAX_PAGERANK_ITERATIONS)
        .expect("max iterations must succeed");
    assert_eq!(ranks.len(), 3);
    let total: f64 = ranks.iter().map(|(_, r)| *r).sum();
    assert!(
        (total - 1.0).abs() < 1e-9,
        "total rank mass drifted: {total}"
    );
}

#[test]
fn empty_masked_matrix_and_degrees_accounting_are_deterministic() {
    let g = graph(1);
    let empty_snap = Snapshot::new(Vec::new());
    let policy = StaticPolicy {
        readable: HashSet::from([g]),
        generation: 1,
    };
    let scope = VisibilityScope::new([g]);
    let empty_matrix = MaskedMatrix::build(&empty_snap, &policy, &scope);
    let accel = ReferenceAccelerator;

    assert!(
        accel
            .degrees(&empty_matrix, &empty_snap, &policy)
            .expect("empty degrees")
            .is_empty()
    );
    assert!(
        accel
            .page_rank(&empty_matrix, &empty_snap, &policy, 1)
            .expect("empty pagerank")
            .is_empty()
    );

    let snap = Snapshot::new(vec![edge(g, 1, "a", "b"), edge(g, 2, "a", "b")]);
    let dedup_matrix = MaskedMatrix::build(&snap, &policy, &scope);
    // Parallel edges between the same subject/object deduplicate to a single adjacency edge.
    assert_eq!(dedup_matrix.edge_count(), 1);
    let degs = accel
        .degrees(&dedup_matrix, &snap, &policy)
        .expect("degrees");
    assert_eq!(
        degs,
        vec![
            (
                term("a"),
                Degree {
                    out_degree: 1,
                    in_degree: 0,
                }
            ),
            (
                term("b"),
                Degree {
                    out_degree: 0,
                    in_degree: 1,
                }
            ),
        ]
    );
}
