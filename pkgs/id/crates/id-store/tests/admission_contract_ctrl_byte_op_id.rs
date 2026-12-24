//! Control-character `OperationId` rejection oracle (#10192).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_store::admission::{LifecycleRejection, OperationId};

#[test]
fn control_byte_operation_id_rejected() {
    for byte in [0x00u8, 0x07, 0x09, 0x0a, 0x1b] {
        let bad = format!("op{}id", char::from(byte));
        let err = OperationId::new(bad).unwrap_err();
        assert!(matches!(err, LifecycleRejection::InvalidLabel { .. }));
        assert_eq!(err.stage(), "input");
    }
}
