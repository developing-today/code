#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::port::{StreamOffset, StreamRecord};

#[test]
fn stream_offset_defaults_to_zero_and_orders_monotonically() {
    assert_eq!(StreamOffset::default(), StreamOffset(0));
    let mut offsets = [StreamOffset(10), StreamOffset(0), StreamOffset(3)];
    offsets.sort();
    assert_eq!(
        offsets,
        [StreamOffset(0), StreamOffset(3), StreamOffset(10)]
    );
}

#[test]
fn stream_record_retains_offset_operation_id_and_binary_payload() {
    let empty = StreamRecord {
        offset: StreamOffset(0),
        operation_id: "op-0".to_owned(),
        payload: vec![],
    };
    let bin = StreamRecord {
        offset: StreamOffset(1),
        operation_id: "op-1".to_owned(),
        payload: vec![0x00, 0xFF, 0x42],
    };

    assert_ne!(empty, bin);
    assert_eq!(bin.clone(), bin);
    assert_eq!(bin.offset, StreamOffset(1));
    assert_eq!(bin.operation_id, "op-1");
    assert_eq!(bin.payload, vec![0x00, 0xFF, 0x42]);
}
