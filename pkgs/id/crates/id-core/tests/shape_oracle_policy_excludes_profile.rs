#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_core::id_shape::{ContentId, HashProfile, Id, IdShapeError, ParsePolicy, parse_id_bytes};

#[test]
fn parse_with_policy_rejects_excluded_profile_in_bytes_and_text() {
    let id = Id::Content(ContentId::of_bytes(HashProfile::AtlasChunkSha256Utf8, b"ok").unwrap());
    let policy = ParsePolicy::only(HashProfile::RawBlake3_256);

    let err_bytes = parse_id_bytes(&id.to_bytes(), &policy).unwrap_err();
    assert!(matches!(err_bytes, IdShapeError::UnsupportedProfile { .. }));

    let err_text = Id::parse_text_with(&id.to_text(), &policy).unwrap_err();
    assert!(matches!(err_text, IdShapeError::UnsupportedProfile { .. }));
}
