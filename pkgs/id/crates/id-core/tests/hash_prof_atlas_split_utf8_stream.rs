#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_core::hash_profile::ProfileDispatch;
use id_core::id_shape::{ContentId, HashProfile};

#[test]
fn atlas_digest_state_handles_multibyte_utf8_split_across_updates() {
    // Euro sign U+20AC = [0xE2, 0x82, 0xAC]
    let full: [u8; 5] = [b'a', 0xe2, 0x82, 0xac, b'z'];
    let expected = ContentId::of_bytes(HashProfile::AtlasChunkSha256Utf8, &full).unwrap();

    let verifier = ProfileDispatch::default()
        .resolve(HashProfile::AtlasChunkSha256Utf8)
        .unwrap();
    let mut state = verifier.start();
    state.update(&full[..2]).unwrap();
    state.update(&full[2..3]).unwrap();
    state.update(&full[3..]).unwrap();
    let digest = state.finish().unwrap();
    assert_eq!(&digest, expected.digest());
}
