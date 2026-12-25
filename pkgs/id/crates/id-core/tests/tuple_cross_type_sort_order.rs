#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::tuple::TupleEncoder;

#[test]
fn cross_type_encoding_follows_documented_tag_order() {
    let keys = [
        TupleEncoder::new().null().build(),
        TupleEncoder::new().bytes(b"\xff").build(),
        TupleEncoder::new().string("z").build(),
        TupleEncoder::new()
            .array(|a| {
                a.int(1);
            })
            .build(),
        TupleEncoder::new().bool(false).build(),
        TupleEncoder::new().bool(true).build(),
        TupleEncoder::new().int(-100).build(),
        TupleEncoder::new().int(0).build(),
        TupleEncoder::new().int(100).build(),
        TupleEncoder::new()
            .float(f64::NEG_INFINITY)
            .unwrap()
            .build(),
    ];

    for pair in keys.windows(2) {
        assert!(pair[0] < pair[1], "{:?} !< {:?}", pair[0], pair[1]);
    }
}
