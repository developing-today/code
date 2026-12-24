#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::graph::term::{ObjectRef, Term};
use id_core::graph::version::{Admission, Resolution, SucceedsEdge, Version, VersionDag};
use id_core::id_shape::{ContentId, HashProfile};

const fn cref(byte: u8) -> ObjectRef {
    ObjectRef::Content(ContentId::new(HashProfile::RawBlake3_256, [byte; 32]))
}

fn ver(byte: u8) -> Version {
    Version {
        id: cref(byte),
        logical_object: Term::typed(1, b"doc-pending".to_vec()),
        schema: 1,
    }
}

#[test]
fn pending_edge_waits_for_both_versions_and_resolves_when_second_arrives() {
    let mut dag = VersionDag::new();
    let edge = SucceedsEdge::new(cref(2), cref(1));

    // Neither version known yet: missing list is deterministically sorted [cref(1), cref(2)]
    assert_eq!(
        dag.admit(edge),
        Ok(Admission::Pending {
            missing: vec![cref(1), cref(2)]
        })
    );
    // Re-admitting same pending edge does not duplicate it in pending()
    assert_eq!(dag.pending(), &[edge]);
    let _ = dag.admit(edge).unwrap();
    assert_eq!(dag.pending().len(), 1);

    // Adding first version leaves edge pending with only cref(2) missing
    let res1 = dag.add_version(ver(1)).unwrap();
    assert_eq!(
        res1,
        vec![Resolution {
            edge,
            outcome: Ok(Admission::Pending {
                missing: vec![cref(2)]
            }),
        }]
    );
    assert_eq!(dag.pending(), &[edge]);

    // Adding second version accepts the edge and empties pending()
    let res2 = dag.add_version(ver(2)).unwrap();
    assert_eq!(
        res2,
        vec![Resolution {
            edge,
            outcome: Ok(Admission::Accepted),
        }]
    );
    assert!(dag.pending().is_empty());
    assert_eq!(dag.edges(), vec![edge]);
}
