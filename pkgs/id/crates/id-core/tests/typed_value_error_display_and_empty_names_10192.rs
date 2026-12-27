#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::typed_value::{FORMAT_VERSION, TypeId, TypedValue, ValueError};

#[test]
fn rejects_empty_type_name_and_non_utf8_profile_and_formats_errors() {
    let empty_name = TypedValue::opaque(TypeId::registered(""), vec![]);
    assert_eq!(
        TypedValue::decode(&empty_name.encode()).unwrap_err(),
        ValueError::EmptyTypeName
    );

    let mut bad_profile = vec![FORMAT_VERSION];
    bad_profile.extend_from_slice(&2u64.to_be_bytes());
    bad_profile.extend_from_slice(&[0xff, 0xfe]);
    assert_eq!(
        TypedValue::decode(&bad_profile).unwrap_err(),
        ValueError::BadProfile
    );

    let sample_errors = [
        ValueError::BadVersion(9),
        ValueError::Truncated,
        ValueError::TrailingBytes,
        ValueError::UnknownTag(7),
        ValueError::TooLarge,
        ValueError::BadProfile,
        ValueError::EmptyTypeName,
        ValueError::InvalidUtf8,
        ValueError::DepthLimit,
    ];
    for err in sample_errors {
        assert!(!err.to_string().is_empty());
    }
}
