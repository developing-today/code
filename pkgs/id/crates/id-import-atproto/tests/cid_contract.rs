#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_import_atproto::cid::{
    Cid, DAG_CBOR_CODEC, SHA2_256_CODE, SHA2_256_LEN, base32_decode, base32_encode, read_varint,
    write_varint,
};

#[test]
fn cid_roundtrips_binary_and_text_representations() {
    assert_eq!(DAG_CBOR_CODEC, 0x71);
    assert_eq!(SHA2_256_CODE, 0x12);
    assert_eq!(SHA2_256_LEN, 32);

    let cid = Cid::for_bytes(b"atproto-cid-contract-payload");
    let raw = cid.to_bytes();
    let (read_back, consumed) = Cid::read_from(&raw).unwrap();
    assert_eq!(consumed, raw.len());
    assert_eq!(read_back, cid);
    assert_eq!(Cid::from_bytes(&raw).unwrap(), cid);
    assert_eq!(Cid::from_digest(*cid.digest()), cid);

    let text = cid.to_string();
    assert!(text.starts_with('b'));
    assert_eq!(Cid::parse(&text).unwrap(), cid);
}

#[test]
fn varint_and_base32_helpers_roundtrip_and_reject_bad_input() {
    let mut buf = Vec::new();
    for &val in &[0u64, 1, 127, 128, 16_384, 1_000_000] {
        buf.clear();
        write_varint(&mut buf, val);
        let mut pos = 0;
        let decoded = read_varint(&buf, &mut pos).unwrap();
        assert_eq!(decoded, val);
        assert_eq!(pos, buf.len());
    }

    let encoded = base32_encode(b"hello world");
    assert_eq!(base32_decode(&encoded).unwrap(), b"hello world");
    assert!(Cid::parse("not-a-valid-cid").is_err());
    assert!(Cid::from_bytes(&[0x00, 0x01]).is_err());
}
