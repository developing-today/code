#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_core::hash_profile::{ProfileDispatch, Verified};
use id_core::id_shape::{ContentId, HashProfile};

#[test]
fn verify_bytes_accepts_valid_utf8_under_atlas_profile() {
    let text = b"atlas-utf8-oracle-text";
    let id = ContentId::of_bytes(HashProfile::AtlasChunkSha256Utf8, text).unwrap();
    let verified = ProfileDispatch::default().verify_bytes(&id, text).unwrap();
    assert_eq!(
        verified,
        Verified {
            profile: HashProfile::AtlasChunkSha256Utf8,
            bytes: text.len() as u64,
        }
    );
}
