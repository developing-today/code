#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::array_address::{ArrayAddress, DecodeError, FORMAT_VERSION};

#[test]
fn empty_and_every_proper_prefix_of_valid_encoding_is_truncated() {
    assert_eq!(ArrayAddress::decode(&[]), Err(DecodeError::Truncated));

    let encoded = ArrayAddress::new(vec![None, Some(b"hello".to_vec()), Some(Vec::new())]).encode();
    for cut in 0..encoded.len() {
        assert_eq!(
            ArrayAddress::decode(&encoded[..cut]),
            Err(DecodeError::Truncated),
            "prefix of len {cut} must fail as Truncated"
        );
    }
}

#[test]
fn declared_slot_count_exceeding_remaining_bytes_is_truncated() {
    let mut raw = vec![FORMAT_VERSION];
    raw.extend_from_slice(&u64::MAX.to_be_bytes());
    assert_eq!(ArrayAddress::decode(&raw), Err(DecodeError::Truncated));
}

#[test]
fn declared_payload_length_exceeding_remaining_bytes_is_truncated() {
    let mut raw = vec![FORMAT_VERSION];
    raw.extend_from_slice(&1u64.to_be_bytes());
    raw.push(0x01); // bytes tag
    raw.extend_from_slice(&100u64.to_be_bytes());
    raw.extend_from_slice(b"short");
    assert_eq!(ArrayAddress::decode(&raw), Err(DecodeError::Truncated));
}

#[test]
fn trailing_bytes_after_complete_value_are_rejected() {
    let mut encoded = ArrayAddress::new(vec![Some(b"ok".to_vec())]).encode();
    encoded.push(0x00);
    assert_eq!(
        ArrayAddress::decode(&encoded),
        Err(DecodeError::TrailingBytes)
    );

    let mut empty_plus = ArrayAddress::empty().encode();
    empty_plus.extend_from_slice(&[1, 2, 3]);
    assert_eq!(
        ArrayAddress::decode(&empty_plus),
        Err(DecodeError::TrailingBytes)
    );
}
