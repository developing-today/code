#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_core::id_shape::{ArrayId, IdShapeError, MAX_ARRAY_SLOTS};

#[test]
fn array_id_rejects_slot_count_above_max_array_slots() {
    let exact = ArrayId::new(vec![None; MAX_ARRAY_SLOTS]);
    assert!(exact.is_ok());

    let over = ArrayId::new(vec![None; MAX_ARRAY_SLOTS + 1]).unwrap_err();
    assert_eq!(
        over,
        IdShapeError::ResourceLimit {
            limit: "array slot count",
            actual: MAX_ARRAY_SLOTS + 1,
        }
    );
}
