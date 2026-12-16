#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::error::Error;

use id_core::graph::term::ObjectRef;
use id_core::graph::version::{VersionError, ref_order_key};
use id_core::id_shape::{ContentId, HashProfile};
use id_core::signed_envelope::EnvelopeId;

#[test]
fn version_error_classes_display_and_ref_order_key_are_stable() {
    let cases = [
        (
            VersionError::WrongLogicalObject,
            "wrong_logical_object",
            "different logical objects",
        ),
        (
            VersionError::InvalidSuccessor("why"),
            "invalid_successor",
            "why",
        ),
        (VersionError::LineageCycle, "lineage_cycle", "cycle"),
        (VersionError::NotSucceeds("bad"), "malformed", "bad"),
        (
            VersionError::NotEquivalent("nope"),
            "not_equivalent",
            "nope",
        ),
    ];
    for (err, expected_class, expected_substr) in cases {
        assert_eq!(err.class(), expected_class);
        assert!(err.to_string().contains(expected_substr));
        assert!((&err as &dyn Error).source().is_none());
    }

    let c_raw = ObjectRef::Content(ContentId::new(HashProfile::RawBlake3_256, [0xff; 32]));
    let e_raw = ObjectRef::Envelope(EnvelopeId::from_content_id(ContentId::new(
        HashProfile::RawBlake3_256,
        [0x00; 32],
    )));
    assert!(ref_order_key(&c_raw) < ref_order_key(&e_raw));
}
