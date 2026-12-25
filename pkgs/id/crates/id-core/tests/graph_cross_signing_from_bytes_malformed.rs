//! Integration tests pinning `id_core::graph::cross_signing::LinkChallenge::from_bytes`
//! malformed and non-canonical encoding rejections.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::canonical_cbor::{Value, encode_canonical};
use id_core::graph::cross_signing::{LINK_DOMAIN, LINK_VERSION, LinkChallenge, LinkError};

fn valid_items() -> Vec<Value> {
    vec![
        Value::UInt(LINK_VERSION),
        Value::Text(LINK_DOMAIN.to_owned()),
        Value::Bytes(vec![1; 32]),
        Value::Bytes(vec![2; 32]),
        Value::Text("same-owner".to_owned()),
        Value::Array(vec![Value::Array(vec![])]),
        Value::Bytes(vec![9, 8, 7]),
        Value::UInt(1_000),
    ]
}

#[test]
fn malformed_shape_key_order_version_and_domain_are_rejected() {
    let non_array = encode_canonical(&Value::UInt(42)).unwrap();
    assert!(matches!(
        LinkChallenge::from_bytes(&non_array),
        Err(LinkError::Malformed(_))
    ));

    let short = encode_canonical(&Value::Array(valid_items()[..7].to_vec())).unwrap();
    assert!(matches!(
        LinkChallenge::from_bytes(&short),
        Err(LinkError::Malformed(_))
    ));

    let mut descending = valid_items();
    descending.swap(2, 3);
    let descending_bytes = encode_canonical(&Value::Array(descending)).unwrap();
    assert!(matches!(
        LinkChallenge::from_bytes(&descending_bytes),
        Err(LinkError::Malformed(_))
    ));

    let mut wrong_version = valid_items();
    wrong_version[0] = Value::UInt(LINK_VERSION + 1);
    let wrong_version_bytes = encode_canonical(&Value::Array(wrong_version)).unwrap();
    assert!(matches!(
        LinkChallenge::from_bytes(&wrong_version_bytes),
        Err(LinkError::Malformed(_))
    ));

    let mut wrong_domain = valid_items();
    wrong_domain[1] = Value::Text("other/domain".to_owned());
    let wrong_domain_bytes = encode_canonical(&Value::Array(wrong_domain)).unwrap();
    assert!(matches!(
        LinkChallenge::from_bytes(&wrong_domain_bytes),
        Err(LinkError::Malformed(_))
    ));

    let mut short_key = valid_items();
    short_key[2] = Value::Bytes(vec![1; 31]);
    let short_key_bytes = encode_canonical(&Value::Array(short_key)).unwrap();
    assert!(matches!(
        LinkChallenge::from_bytes(&short_key_bytes),
        Err(LinkError::Malformed(_))
    ));
}
