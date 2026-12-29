//! Spec-derived table-driven integration tests for `id_core::graph::accelerator`.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::graph::accelerator::{
    AccelError, Degree, GraphAcceleratorPort, MAX_PAGERANK_ITERATIONS, MaskedMatrix,
    ReferenceAccelerator, VisibilityScope,
};
use id_core::graph::query::{DisclosureProfile, GraphReadPolicy, Snapshot, StoredAssertion};
use id_core::graph::term::{Term, Triple};
use id_core::id_shape::{ContentId, HashProfile};
use id_core::signed_envelope::{EnvelopeId, LogicalGraphId};

struct EpochPolicy {
    allowed: LogicalGraphId,
    generation: u64,
}

impl GraphReadPolicy for EpochPolicy {
    fn may_read(&self, graph: &LogicalGraphId) -> bool {
        *graph == self.allowed
    }

    fn disclosure_profile(&self) -> DisclosureProfile {
        DisclosureProfile::LowDisclosure
    }

    fn authority_generation(&self) -> u64 {
        self.generation
    }
}

fn term(label: &str) -> Term {
    Term::Typed {
        type_tag: 1,
        bytes: label.as_bytes().to_vec(),
    }
}

fn assertion(tag: u8, graph: LogicalGraphId, s: &str, p: &str, o: &str) -> StoredAssertion {
    StoredAssertion {
        record: EnvelopeId::from_content_id(ContentId::new(HashProfile::RawBlake3_256, [tag; 32])),
        index: 0,
        graph,
        triple: Triple {
            subject: term(s),
            predicate: term(p),
            object: term(o),
        },
        source_record: None,
    }
}

#[test]
fn visibility_scope_and_masked_matrix_filter_edges_and_deduplicate() {
    let g_vis = LogicalGraphId::new([1; 32]);
    let g_out = LogicalGraphId::new([2; 32]);
    let g_denied = LogicalGraphId::new([3; 32]);

    let scope = VisibilityScope::new([g_vis, g_denied]);
    assert!(scope.contains(&g_vis));
    assert!(scope.contains(&g_denied));
    assert!(!scope.contains(&g_out));

    let policy = EpochPolicy {
        allowed: g_vis,
        generation: 7,
    };
    let snapshot = Snapshot::new(vec![
        assertion(1, g_vis, "a", "p1", "b"),
        assertion(2, g_vis, "a", "p2", "b"), // duplicate (a -> b) collapses to 1 edge
        assertion(3, g_vis, "b", "p1", "c"),
        assertion(4, g_out, "c", "p1", "d"),    // out of scope
        assertion(5, g_denied, "c", "p1", "e"), // denied by policy
    ]);

    let matrix = MaskedMatrix::build(&snapshot, &policy, &scope);
    assert_eq!(matrix.frontier(), snapshot.visible_frontier(&policy));
    assert_eq!(matrix.policy_epoch(), 7);
    assert_eq!(matrix.nodes().len(), 3);
    assert_eq!(matrix.edge_count(), 2);

    let accel = ReferenceAccelerator;
    let degs = accel.degrees(&matrix, &snapshot, &policy).unwrap();
    assert_eq!(
        degs,
        vec![
            (
                term("a"),
                Degree {
                    out_degree: 1,
                    in_degree: 0,
                },
            ),
            (
                term("b"),
                Degree {
                    out_degree: 1,
                    in_degree: 1,
                },
            ),
            (
                term("c"),
                Degree {
                    out_degree: 0,
                    in_degree: 1,
                },
            ),
        ]
    );
}

#[test]
fn reachable_and_pagerank_bounds_table() {
    let g = LogicalGraphId::new([9; 32]);
    let policy = EpochPolicy {
        allowed: g,
        generation: 1,
    };
    let scope = VisibilityScope::new([g]);
    let snapshot = Snapshot::new(vec![
        assertion(1, g, "a", "edge", "b"),
        assertion(2, g, "b", "edge", "c"),
        assertion(3, g, "c", "edge", "d"),
    ]);
    let matrix = MaskedMatrix::build(&snapshot, &policy, &scope);
    let accel = ReferenceAccelerator;

    let hop_cases: &[(u32, usize)] = &[(1, 2), (2, 3), (3, 4), (10, 4)];
    for &(hops, expected_len) in hop_cases {
        let reached = accel
            .reachable(&matrix, &snapshot, &policy, &term("a"), hops)
            .unwrap();
        assert_eq!(reached.len(), expected_len, "hops={hops}");
    }

    let zero_hops = accel
        .reachable(&matrix, &snapshot, &policy, &term("a"), 0)
        .unwrap_err();
    assert_eq!(zero_hops.class(), "limit_exceeded");

    let missing = accel
        .reachable(&matrix, &snapshot, &policy, &term("ghost"), 2)
        .unwrap_err();
    assert_eq!(missing, AccelError::UnknownNode);
    assert_eq!(missing.class(), "unknown_node");

    // PageRank iteration bounds
    for bad_iters in [0, MAX_PAGERANK_ITERATIONS + 1] {
        let err = accel
            .page_rank(&matrix, &snapshot, &policy, bad_iters)
            .unwrap_err();
        assert_eq!(err.class(), "limit_exceeded");
    }

    let ranks = accel.page_rank(&matrix, &snapshot, &policy, 20).unwrap();
    assert_eq!(ranks.len(), 4);
    let total: f64 = ranks.iter().map(|(_, score)| *score).sum();
    assert!(
        (total - 1.0).abs() < 1e-6,
        "ranks must sum to 1.0, got {total}"
    );
}

#[test]
fn stale_mask_rejected_on_epoch_or_frontier_change() {
    let g = LogicalGraphId::new([4; 32]);
    let policy_v1 = EpochPolicy {
        allowed: g,
        generation: 1,
    };
    let policy_v2 = EpochPolicy {
        allowed: g,
        generation: 2,
    };
    let scope = VisibilityScope::new([g]);
    let snap1 = Snapshot::new(vec![assertion(1, g, "a", "p", "b")]);
    let snap2 = Snapshot::new(vec![
        assertion(1, g, "a", "p", "b"),
        assertion(2, g, "b", "p", "c"),
    ]);

    let matrix = MaskedMatrix::build(&snap1, &policy_v1, &scope);
    let accel = ReferenceAccelerator;

    // Epoch changed
    let err_epoch = accel.degrees(&matrix, &snap1, &policy_v2).unwrap_err();
    assert_eq!(err_epoch, AccelError::StaleMask);
    assert_eq!(err_epoch.class(), "stale_mask");

    // Frontier changed
    let err_frontier = accel.page_rank(&matrix, &snap2, &policy_v1, 5).unwrap_err();
    assert_eq!(err_frontier, AccelError::StaleMask);
    assert_eq!(err_frontier.class(), "stale_mask");
}
