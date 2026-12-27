#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_core::hash_profile::COMPILED_VERIFIERS;
use id_core::id_shape::HashProfile;

#[test]
fn compiled_verifiers_match_all_hash_profiles() {
    assert_eq!(COMPILED_VERIFIERS.len(), HashProfile::ALL.len());
    assert_eq!(COMPILED_VERIFIERS[0].profile(), HashProfile::RawBlake3_256);
    assert_eq!(
        COMPILED_VERIFIERS[0].token(),
        HashProfile::RawBlake3_256.token()
    );
    assert_eq!(
        COMPILED_VERIFIERS[1].profile(),
        HashProfile::AtlasChunkSha256Utf8
    );
    assert_eq!(
        COMPILED_VERIFIERS[1].token(),
        HashProfile::AtlasChunkSha256Utf8.token()
    );
}
