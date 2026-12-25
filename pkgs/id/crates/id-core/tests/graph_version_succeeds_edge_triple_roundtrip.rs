#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::graph::term::{ObjectRef, Term, Triple};
use id_core::graph::version::{
    RELATION_NAME_TAG, SUCCEEDS_NAME, SucceedsEdge, VersionError, succeeds_predicate,
};
use id_core::id_shape::{ContentId, HashProfile};

const fn cref(byte: u8) -> ObjectRef {
    ObjectRef::Content(ContentId::new(HashProfile::RawBlake3_256, [byte; 32]))
}

#[test]
fn succeeds_edge_roundtrips_through_triple_and_rejects_non_succeeds_triples() {
    assert_eq!(RELATION_NAME_TAG, 1);
    assert_eq!(SUCCEEDS_NAME, b"id/succeeds");
    assert_eq!(
        succeeds_predicate(),
        Term::typed(1, b"id/succeeds".to_vec())
    );

    let edge = SucceedsEdge::new(cref(1), cref(2));
    let triple = edge.to_triple();
    assert_eq!(triple.predicate, succeeds_predicate());
    assert_eq!(SucceedsEdge::from_triple(&triple), Ok(edge));

    let wrong_pred = Triple::new(
        Term::Object(cref(1)),
        Term::typed(1, b"id/other".to_vec()),
        Term::Object(cref(2)),
    );
    assert!(matches!(
        SucceedsEdge::from_triple(&wrong_pred),
        Err(VersionError::NotSucceeds(_))
    ));

    let non_ref_subject = Triple::new(
        Term::typed(1, b"not-a-ref".to_vec()),
        succeeds_predicate(),
        Term::Object(cref(2)),
    );
    assert!(matches!(
        SucceedsEdge::from_triple(&non_ref_subject),
        Err(VersionError::NotSucceeds(_))
    ));
}
