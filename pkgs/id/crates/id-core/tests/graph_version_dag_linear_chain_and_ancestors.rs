#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::graph::term::{ObjectRef, Term};
use id_core::graph::version::{Admission, SucceedsEdge, Version, VersionDag};
use id_core::id_shape::{ContentId, HashProfile};

const fn cref(byte: u8) -> ObjectRef {
    ObjectRef::Content(ContentId::new(HashProfile::RawBlake3_256, [byte; 32]))
}

fn ver(byte: u8) -> Version {
    Version {
        id: cref(byte),
        logical_object: Term::typed(1, b"doc-1".to_vec()),
        schema: 1,
    }
}

#[test]
fn linear_chain_populates_forward_reverse_and_transitive_ancestor_indices() {
    let mut dag = VersionDag::new();
    for b in [1u8, 2, 3] {
        assert_eq!(
            dag.add_version(ver(b)).unwrap(),
            [] as [id_core::graph::version::Resolution; 0]
        );
    }

    assert_eq!(
        dag.admit(SucceedsEdge::new(cref(1), cref(2))),
        Ok(Admission::Accepted)
    );
    assert_eq!(
        dag.admit(SucceedsEdge::new(cref(2), cref(3))),
        Ok(Admission::Accepted)
    );

    assert_eq!(dag.successors_of(&cref(1)), vec![cref(2)]);
    assert_eq!(dag.predecessors_of(&cref(3)), vec![cref(2)]);
    assert_eq!(dag.ancestors(&cref(1)), vec![]);
    assert_eq!(dag.ancestors(&cref(2)), vec![cref(1)]);
    assert_eq!(dag.ancestors(&cref(3)), vec![cref(1), cref(2)]);
    assert_eq!(
        dag.edges(),
        vec![
            SucceedsEdge::new(cref(1), cref(2)),
            SucceedsEdge::new(cref(2), cref(3)),
        ]
    );
}
