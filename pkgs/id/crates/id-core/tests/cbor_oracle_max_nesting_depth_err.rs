#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_core::canonical_cbor::{
    CborError, MAX_NESTING_DEPTH, Value, decode_canonical, encode_canonical,
};

#[test]
fn canonical_cbor_enforces_max_nesting_depth_on_encode_and_decode() {
    let mut deep = Value::Null;
    for _ in 0..=MAX_NESTING_DEPTH {
        deep = Value::Array(vec![deep]);
    }
    assert_eq!(encode_canonical(&deep), Err(CborError::TooDeeplyNested));

    let mut raw = vec![0x81_u8; (MAX_NESTING_DEPTH as usize) + 1];
    raw.push(0xf6);
    assert_eq!(decode_canonical(&raw), Err(CborError::TooDeeplyNested));
}
