#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeMap;

use cbor_core::Value;
use id_core::membership::body::{CLAIM, TAG, VERSION, decode_body};

#[test]
fn claim_bytes_match_four_element_array_header_and_tag() {
    assert_eq!(TAG, "group.op");
    assert_eq!(VERSION, 1);
    assert_eq!(CLAIM[0], 0x84);
    let encoded_tag = Value::TextString(TAG.into()).encode();
    assert_eq!(&CLAIM[1..], encoded_tag.as_slice());
}

#[test]
fn bodies_without_claim_prefix_are_classified_as_content() {
    let cases: Vec<Vec<u8>> = vec![
        Vec::new(),
        b"plain content payload".to_vec(),
        CLAIM[..CLAIM.len() - 1].to_vec(),
        Value::Array(vec![
            Value::TextString(TAG.into()),
            Value::Unsigned(VERSION),
        ])
        .encode(),
        Value::Array(vec![
            Value::TextString("other.op".into()),
            Value::Unsigned(VERSION),
            Value::TextString("remove".into()),
            Value::Array(Vec::new()),
        ])
        .encode(),
        Value::Map(BTreeMap::from([(
            Value::TextString("kind".into()),
            Value::TextString("note".into()),
        )]))
        .encode(),
    ];

    for bytes in &cases {
        assert_eq!(decode_body(bytes).unwrap(), None);
    }
}
