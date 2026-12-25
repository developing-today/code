#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::graph::term::{ObjectRef, Term};
use id_core::graph::version::{Admission, SucceedsEdge, Version, VersionDag, VersionError};
use id_core::id_shape::{ContentId, HashProfile};

const fn cref(byte: u8) -> ObjectRef {
    ObjectRef::Content(ContentId::new(HashProfile::RawBlake3_256, [byte; 32]))
}

fn ver(byte: u8) -> Version {
    Version {
        id: cref(byte),
        logical_object: Term::typed(1, b"doc-cycle".to_vec()),
        schema: 1,
    }
}

#[test]
fn self_edge_and_two_or_three_hop_cycles_are_rejected() {
    let mut dag = VersionDag::new();
    for b in [1u8, 2, 3] {
        dag.add_version(ver(b)).unwrap();
    }

    assert!(matches!(
        dag.admit(SucceedsEdge::new(cref(1), cref(1))),
        Err(VersionError::InvalidSuccessor(_))
    ));

    assert_eq!(
        dag.admit(SucceedsEdge::new(cref(1), cref(2))),
        Ok(Admission::Accepted)
    );
    assert_eq!(
        dag.admit(SucceedsEdge::new(cref(2), cref(1))),
        Err(VersionError::LineageCycle)
    );

    assert_eq!(
        dag.admit(SucceedsEdge::new(cref(2), cref(3))),
        Ok(Admission::Accepted)
    );
    assert_eq!(
        dag.admit(SucceedsEdge::new(cref(3), cref(1))),
        Err(VersionError::LineageCycle)
    );
}
