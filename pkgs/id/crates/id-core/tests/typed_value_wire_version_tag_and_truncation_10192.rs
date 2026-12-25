#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::typed_value::{FORMAT_VERSION, PROFILE_V1, TypedValue, ValueError};

#[test]
fn rejects_bad_version_unknown_tag_truncation_and_trailing_bytes() {
    assert_eq!(TypedValue::decode(&[]).unwrap_err(), ValueError::Truncated);

    let valid = TypedValue::integer(123).encode();
    let mut bad_ver = valid.clone();
    bad_ver[0] = FORMAT_VERSION + 1;
    assert_eq!(
        TypedValue::decode(&bad_ver).unwrap_err(),
        ValueError::BadVersion(FORMAT_VERSION + 1)
    );

    let mut trailing = valid.clone();
    trailing.push(0x00);
    assert_eq!(
        TypedValue::decode(&trailing).unwrap_err(),
        ValueError::TrailingBytes
    );

    assert_eq!(
        TypedValue::decode(&valid[..valid.len() - 1]).unwrap_err(),
        ValueError::Truncated
    );

    // Build wire frame with unknown type tag 0x09 after version + profile.
    let mut bad_tag = vec![FORMAT_VERSION];
    bad_tag.extend_from_slice(&(PROFILE_V1.len() as u64).to_be_bytes());
    bad_tag.extend_from_slice(PROFILE_V1.as_bytes());
    bad_tag.push(0x09);
    assert_eq!(
        TypedValue::decode(&bad_tag).unwrap_err(),
        ValueError::UnknownTag(0x09)
    );
}
