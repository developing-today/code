#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_import_atproto::cid::{Cid, DAG_CBOR_CODEC, SHA2_256_CODE, SHA2_256_LEN};

#[test]
fn cid_for_bytes_roundtrips_binary_and_string_forms() {
    assert_eq!(DAG_CBOR_CODEC, 0x71);
    assert_eq!(SHA2_256_CODE, 0x12);
    assert_eq!(SHA2_256_LEN, 32);

    let cid = Cid::for_bytes(b"atproto-block-b87");
    let raw = cid.to_bytes();
    assert_eq!(raw.len(), 36);

    let (parsed_inline, used) = Cid::read_from(&raw).unwrap();
    assert_eq!(parsed_inline, cid);
    assert_eq!(used, raw.len());
    assert_eq!(Cid::from_bytes(&raw).unwrap(), cid);

    let text = cid.to_string();
    assert!(text.starts_with('b'));
    assert_eq!(Cid::parse(&text).unwrap(), cid);
}

#[test]
fn cid_from_digest_preserves_exact_digest_bytes() {
    let digest = [0xab; SHA2_256_LEN];
    let cid = Cid::from_digest(digest);
    assert_eq!(cid.digest(), &digest);

    let json = serde_json::to_string(&cid).unwrap();
    let back: Cid = serde_json::from_str(&json).unwrap();
    assert_eq!(back, cid);
}

#[test]
fn cid_rejects_trailing_bytes_wrong_prefix_and_bad_codec() {
    let cid = Cid::for_bytes(b"payload");
    let mut with_extra = cid.to_bytes();
    with_extra.push(0x00);
    assert!(Cid::from_bytes(&with_extra).is_err());

    let mut bad_codec = cid.to_bytes();
    bad_codec[1] = 0x56;
    assert!(Cid::from_bytes(&bad_codec).is_err());

    assert!(Cid::parse("znotbase32").is_err());
    assert!(Cid::parse("b!!!").is_err());
}
