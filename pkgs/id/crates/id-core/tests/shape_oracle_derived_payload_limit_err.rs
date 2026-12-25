#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_core::id_shape::{DerivedId, DerivedKind, IdShapeError, MAX_DERIVED_PAYLOAD_BYTES};

#[test]
fn derived_id_rejects_payload_exceeding_max_derived_payload_bytes() {
    let exact = DerivedId::new(DerivedKind::Stream, vec![0x01; MAX_DERIVED_PAYLOAD_BYTES]);
    assert!(exact.is_ok());

    let over = DerivedId::new(
        DerivedKind::Stream,
        vec![0x01; MAX_DERIVED_PAYLOAD_BYTES + 1],
    )
    .unwrap_err();
    assert_eq!(
        over,
        IdShapeError::ResourceLimit {
            limit: "derived payload bytes",
            actual: MAX_DERIVED_PAYLOAD_BYTES + 1,
        }
    );
}
