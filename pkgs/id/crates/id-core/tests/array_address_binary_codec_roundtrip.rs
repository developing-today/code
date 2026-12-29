#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::array_address::{ArrayAddress, FORMAT_VERSION};

#[test]
fn format_version_is_one_and_empty_encoding_is_nine_bytes() {
    assert_eq!(FORMAT_VERSION, 0x01);
    let encoded = ArrayAddress::empty().encode();
    assert_eq!(encoded, vec![0x01, 0, 0, 0, 0, 0, 0, 0, 0]);
    let decoded = ArrayAddress::decode(&encoded).unwrap();
    assert_eq!(decoded, ArrayAddress::empty());
    assert_eq!(decoded.encode(), encoded);
}

#[test]
fn mixed_slots_roundtrip_and_preserve_canonical_bytes() {
    let cases = vec![
        ArrayAddress::new(vec![None]),
        ArrayAddress::new(vec![Some(Vec::new())]),
        ArrayAddress::new(vec![None, Some(Vec::new()), Some(b"alpha".to_vec()), None]),
        ArrayAddress::new(vec![Some((0u8..=255u8).collect())]),
        ArrayAddress::new(vec![Some(vec![0, 1, 2]), Some(vec![255, 254]), None, None]),
    ];

    for addr in cases {
        let bytes = addr.encode();
        assert_eq!(bytes[0], FORMAT_VERSION);
        let decoded = ArrayAddress::decode(&bytes).unwrap();
        assert_eq!(decoded, addr);
        assert_eq!(decoded.encode(), bytes);
    }
}

#[test]
fn null_and_empty_bytes_produce_distinct_binary_encodings() {
    let null_bytes = ArrayAddress::new(vec![None]).encode();
    let empty_bytes = ArrayAddress::new(vec![Some(Vec::new())]).encode();
    assert_ne!(null_bytes, empty_bytes);
    assert_eq!(null_bytes.len(), 1 + 8 + 1);
    assert_eq!(empty_bytes.len(), 1 + 8 + 1 + 8);
}
