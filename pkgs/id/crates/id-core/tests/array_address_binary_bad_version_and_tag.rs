#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::array_address::{ArrayAddress, DecodeError, FORMAT_VERSION};

#[test]
fn bad_version_bytes_are_rejected() {
    for bad in [0x00u8, 0x02, 0x7f, 0xff] {
        assert_ne!(bad, FORMAT_VERSION);
        let mut raw = vec![bad];
        raw.extend_from_slice(&0u64.to_be_bytes());
        assert_eq!(
            ArrayAddress::decode(&raw),
            Err(DecodeError::BadVersion(bad))
        );
    }
}

#[test]
fn unknown_slot_tags_are_rejected() {
    for bad_tag in [0x02u8, 0x03, 0x80, 0xff] {
        let mut raw = vec![FORMAT_VERSION];
        raw.extend_from_slice(&1u64.to_be_bytes());
        raw.push(bad_tag);
        assert_eq!(
            ArrayAddress::decode(&raw),
            Err(DecodeError::UnknownTag(bad_tag))
        );
    }
}

#[test]
fn unknown_tag_in_second_slot_after_valid_first_slot_is_rejected() {
    let mut raw = vec![FORMAT_VERSION];
    raw.extend_from_slice(&2u64.to_be_bytes());
    raw.push(0x00); // valid null slot
    raw.push(0x09); // invalid tag
    assert_eq!(
        ArrayAddress::decode(&raw),
        Err(DecodeError::UnknownTag(0x09))
    );
}
