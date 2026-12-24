#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_core::hash_profile::{DEFAULT_MAX_CONTENT_BYTES, ProfileDispatch};
use id_core::id_shape::{HashProfile, IdShapeError, ParsePolicy};

#[test]
fn profile_dispatch_rejects_policy_excluded_profile() {
    let dispatch = ProfileDispatch::new(
        ParsePolicy::only(HashProfile::RawBlake3_256),
        DEFAULT_MAX_CONTENT_BYTES,
    );
    assert!(dispatch.resolve(HashProfile::RawBlake3_256).is_ok());
    let err = dispatch
        .resolve(HashProfile::AtlasChunkSha256Utf8)
        .unwrap_err();
    assert_eq!(
        err,
        IdShapeError::UnsupportedProfile {
            profile: HashProfile::AtlasChunkSha256Utf8.token().to_owned(),
        }
    );
}
