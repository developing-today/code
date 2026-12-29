//! Spec-derived test table for `id_core::graph::version` (#20793, #20785).
//!
//! Covers `succeeds` predicate constants, error classes, triple conversion,
//! `VersionDag` pending edge resolution, ancestry/cycle guards, branching
//! `HeadView` with owner selection, and `adapt_supersede` equivalence checks.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::graph::term::{ObjectRef, Term, Triple};
use id_core::graph::version::{
    Admission, HeadView, LegacySupersede, RELATION_NAME_TAG, SUCCEEDS_NAME, SucceedsEdge, Version,
    VersionDag, VersionError, adapt_supersede, succeeds_predicate,
};
use id_core::id_shape::{ContentId, HashProfile};
use id_core::signed_envelope::EnvelopeId;

fn env_ref(seed: u8) -> ObjectRef {
    ObjectRef::Envelope(EnvelopeId::from_content_id(ContentId::new(
        HashProfile::RawBlake3_256,
        [seed; 32],
    )))
}

fn logical(name: &str) -> Term {
    Term::typed(10, name.as_bytes().to_vec())
}

fn ver(seed: u8, obj: &str, schema: u64) -> Version {
    Version {
        id: env_ref(seed),
        logical_object: logical(obj),
        schema,
    }
}

#[test]
fn version_constants_predicate_and_error_class_table() {
    assert_eq!(RELATION_NAME_TAG, 1);
    assert_eq!(SUCCEEDS_NAME, b"id/succeeds");
    assert_eq!(
        succeeds_predicate(),
        Term::typed(RELATION_NAME_TAG, SUCCEEDS_NAME.to_vec())
    );

    let cases: [(VersionError, &str); 5] = [
        (VersionError::WrongLogicalObject, "wrong_logical_object"),
        (VersionError::InvalidSuccessor("self"), "invalid_successor"),
        (VersionError::LineageCycle, "lineage_cycle"),
        (VersionError::NotSucceeds("pred"), "malformed"),
        (VersionError::NotEquivalent("signer"), "not_equivalent"),
    ];
    for (err, expected) in cases {
        assert_eq!(err.class(), expected);
        assert!(!err.to_string().is_empty());
    }
}

#[test]
fn succeeds_edge_triple_round_trip_and_rejections() {
    let edge = SucceedsEdge::new(env_ref(1), env_ref(2));
    let triple = edge.to_triple();
    assert_eq!(SucceedsEdge::from_triple(&triple).unwrap(), edge);

    let wrong_pred = Triple::new(
        Term::Object(env_ref(1)),
        Term::typed(1, b"id/other".to_vec()),
        Term::Object(env_ref(2)),
    );
    assert!(matches!(
        SucceedsEdge::from_triple(&wrong_pred),
        Err(VersionError::NotSucceeds(_))
    ));

    let typed_end = Triple::new(
        Term::typed(1, b"not-a-ref".to_vec()),
        succeeds_predicate(),
        Term::Object(env_ref(2)),
    );
    assert!(matches!(
        SucceedsEdge::from_triple(&typed_end),
        Err(VersionError::NotSucceeds(_))
    ));
}

#[test]
fn version_dag_pending_resolution_ancestry_and_rejections() {
    let mut dag = VersionDag::new();
    let v1 = env_ref(1);
    let v2 = env_ref(2);
    let v3 = env_ref(3);
    let other_obj = env_ref(4);
    let other_schema = env_ref(5);

    // Self-edge rejected immediately.
    assert!(matches!(
        dag.admit(SucceedsEdge::new(v1, v1)),
        Err(VersionError::InvalidSuccessor(_))
    ));

    // Edge admitted before versions arrive stays pending.
    let e12 = SucceedsEdge::new(v1, v2);
    assert!(matches!(
        dag.admit(e12).unwrap(),
        Admission::Pending { missing } if missing.len() == 2
    ));
    assert_eq!(dag.pending(), &[e12]);

    // Adding v1 leaves e12 pending on v2; adding v2 resolves and accepts e12.
    let res1 = dag.add_version(ver(1, "doc-a", 1)).unwrap();
    assert_eq!(res1.len(), 1);
    assert!(matches!(res1[0].outcome, Ok(Admission::Pending { .. })));

    let res2 = dag.add_version(ver(2, "doc-a", 1)).unwrap();
    assert_eq!(res2.len(), 1);
    assert_eq!(res2[0].outcome, Ok(Admission::Accepted));
    assert!(dag.pending().is_empty());

    // Conflicting re-insertion of v1 fails.
    assert!(matches!(
        dag.add_version(ver(1, "doc-b", 1)),
        Err(VersionError::InvalidSuccessor(_))
    ));

    // Cross-object and cross-schema edges rejected.
    dag.add_version(ver(4, "doc-other", 1)).unwrap();
    dag.add_version(ver(5, "doc-a", 2)).unwrap();
    assert_eq!(
        dag.admit(SucceedsEdge::new(v2, other_obj)).unwrap_err(),
        VersionError::WrongLogicalObject
    );
    assert!(matches!(
        dag.admit(SucceedsEdge::new(v2, other_schema)),
        Err(VersionError::InvalidSuccessor(_))
    ));

    // Chain v1 -> v2 -> v3, then reject cycle v3 -> v1.
    dag.add_version(ver(3, "doc-a", 1)).unwrap();
    assert_eq!(
        dag.admit(SucceedsEdge::new(v2, v3)).unwrap(),
        Admission::Accepted
    );
    assert_eq!(
        dag.admit(SucceedsEdge::new(v3, v1)).unwrap_err(),
        VersionError::LineageCycle
    );
    assert_eq!(dag.successors_of(&v1), vec![v2]);
    assert_eq!(dag.predecessors_of(&v3), vec![v2]);
    assert_eq!(dag.ancestors(&v3), vec![v1, v2]);
    assert_eq!(dag.edges().len(), 2);
}

#[test]
fn version_dag_head_view_branching_and_owner_selection() {
    let mut dag = VersionDag::new();
    let obj = logical("doc-branch");
    assert_eq!(dag.head_view(&obj, None), HeadView::Empty);

    let v1 = env_ref(1);
    let v2a = env_ref(2);
    let v2b = env_ref(3);
    dag.add_version(ver(1, "doc-branch", 1)).unwrap();
    assert_eq!(dag.head_view(&obj, None), HeadView::Single(v1));

    dag.add_version(ver(2, "doc-branch", 1)).unwrap();
    dag.add_version(ver(3, "doc-branch", 1)).unwrap();
    dag.admit(SucceedsEdge::new(v1, v2a)).unwrap();
    dag.admit(SucceedsEdge::new(v1, v2b)).unwrap();

    assert_eq!(
        dag.head_view(&obj, None),
        HeadView::Branches(vec![v2a, v2b])
    );
    assert_eq!(
        dag.head_view(&obj, Some(&v2b)),
        HeadView::Selected {
            head: v2b,
            alternatives: vec![v2a],
        }
    );
    // Selection of non-head v1 is ignored and branches are shown.
    assert_eq!(
        dag.head_view(&obj, Some(&v1)),
        HeadView::Branches(vec![v2a, v2b])
    );
}

#[test]
fn adapt_supersede_equivalence_and_rejection_table() {
    let v1 = ver(1, "doc", 1);
    let v2 = ver(2, "doc", 1);
    let v_other_obj = ver(3, "other", 1);
    let v_other_schema = ver(4, "doc", 2);
    let sup = LegacySupersede {
        previous: v1.id,
        replacement: v2.id,
    };

    assert_eq!(
        adapt_supersede(&sup, &v1, &v2, true).unwrap(),
        SucceedsEdge::new(v1.id, v2.id)
    );
    assert!(matches!(
        adapt_supersede(&sup, &v1, &v2, false),
        Err(VersionError::NotEquivalent(_))
    ));
    assert!(matches!(
        adapt_supersede(&sup, &v2, &v1, true),
        Err(VersionError::NotEquivalent(_))
    ));
    assert!(matches!(
        adapt_supersede(
            &LegacySupersede {
                previous: v1.id,
                replacement: v1.id,
            },
            &v1,
            &v1,
            true,
        ),
        Err(VersionError::NotEquivalent(_))
    ));
    assert!(matches!(
        adapt_supersede(
            &LegacySupersede {
                previous: v1.id,
                replacement: v_other_obj.id,
            },
            &v1,
            &v_other_obj,
            true,
        ),
        Err(VersionError::NotEquivalent(_))
    ));
    assert!(matches!(
        adapt_supersede(
            &LegacySupersede {
                previous: v1.id,
                replacement: v_other_schema.id,
            },
            &v1,
            &v_other_schema,
            true,
        ),
        Err(VersionError::NotEquivalent(_))
    ));
}
