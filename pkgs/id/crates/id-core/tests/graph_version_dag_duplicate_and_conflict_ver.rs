#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::graph::term::{ObjectRef, Term};
use id_core::graph::version::{Version, VersionDag, VersionError};
use id_core::id_shape::{ContentId, HashProfile};

const fn cref(byte: u8) -> ObjectRef {
    ObjectRef::Content(ContentId::new(HashProfile::RawBlake3_256, [byte; 32]))
}

#[test]
fn identical_readd_is_noop_while_conflicting_contents_fail() {
    let mut dag = VersionDag::new();
    let v1 = Version {
        id: cref(1),
        logical_object: Term::typed(1, b"doc".to_vec()),
        schema: 1,
    };
    assert_eq!(
        dag.add_version(v1.clone()).unwrap(),
        [] as [id_core::graph::version::Resolution; 0]
    );
    assert_eq!(
        dag.add_version(v1).unwrap(),
        [] as [id_core::graph::version::Resolution; 0]
    );

    let diff_schema = Version {
        id: cref(1),
        logical_object: Term::typed(1, b"doc".to_vec()),
        schema: 2,
    };
    assert!(matches!(
        dag.add_version(diff_schema),
        Err(VersionError::InvalidSuccessor(_))
    ));

    let diff_obj = Version {
        id: cref(1),
        logical_object: Term::typed(1, b"other".to_vec()),
        schema: 1,
    };
    assert!(matches!(
        dag.add_version(diff_obj),
        Err(VersionError::InvalidSuccessor(_))
    ));
}
