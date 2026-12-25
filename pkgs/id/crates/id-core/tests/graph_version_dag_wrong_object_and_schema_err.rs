#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::graph::term::{ObjectRef, Term};
use id_core::graph::version::{SucceedsEdge, Version, VersionDag, VersionError};
use id_core::id_shape::{ContentId, HashProfile};

const fn cref(byte: u8) -> ObjectRef {
    ObjectRef::Content(ContentId::new(HashProfile::RawBlake3_256, [byte; 32]))
}

#[test]
fn cross_object_and_cross_schema_edges_are_rejected() {
    let mut dag = VersionDag::new();
    let doc_a = Term::typed(1, b"doc-a".to_vec());
    let doc_b = Term::typed(1, b"doc-b".to_vec());

    dag.add_version(Version {
        id: cref(1),
        logical_object: doc_a.clone(),
        schema: 1,
    })
    .unwrap();
    dag.add_version(Version {
        id: cref(2),
        logical_object: doc_b,
        schema: 1,
    })
    .unwrap();
    dag.add_version(Version {
        id: cref(3),
        logical_object: doc_a,
        schema: 2,
    })
    .unwrap();

    assert_eq!(
        dag.admit(SucceedsEdge::new(cref(1), cref(2))),
        Err(VersionError::WrongLogicalObject)
    );
    assert!(matches!(
        dag.admit(SucceedsEdge::new(cref(1), cref(3))),
        Err(VersionError::InvalidSuccessor(_))
    ));
}
