#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! Spec-derived test table: `hash_profile` compiled verifiers, streaming `DigestState`,
//! `ProfileDispatch` policy gating, and content verification (issue #20793).
//!
//! Contract in `pkgs/id/crates/id-core/src/hash_profile.rs`:
//! - `DEFAULT_MAX_CONTENT_BYTES == 64 << 30`, `COMPILED_VERIFIERS` exposes both
//!   `RawBlake3_256` and `AtlasChunkSha256Utf8`.
//! - Streaming `DigestState::update` + `finish` matches `HashProfile::digest` across
//!   arbitrary chunk boundaries; `AtlasChunkSha256Utf8` rejects non-UTF-8 bytes.
//! - `ProfileDispatch` enforces `ParsePolicy` admission on `resolve`, `resolve_token`,
//!   `verify_bytes`, and `verify_content`, rejecting mismatches with `DigestMismatch`
//!   and over-limit streams with `ResourceLimit`.

use std::io::Cursor;

use id_core::hash_profile::{
    COMPILED_VERIFIERS, DEFAULT_MAX_CONTENT_BYTES, ProfileDispatch, VerifyError,
};
use id_core::id_shape::{ContentId, HashProfile, IdShapeError, ParsePolicy};

#[test]
fn spec_table_hash_profile_verifiers_and_streaming_digest() {
    assert_eq!(DEFAULT_MAX_CONTENT_BYTES, 64 << 30);
    assert_eq!(COMPILED_VERIFIERS.len(), 2);

    let payload = b"deterministic streaming hash payload across chunks";
    for verifier in &COMPILED_VERIFIERS {
        let mut state = verifier.start();
        assert_eq!(state.profile(), verifier.profile());
        assert_eq!(verifier.token(), verifier.profile().token());
        state.update(&payload[..11]).unwrap();
        state.update(&payload[11..29]).unwrap();
        state.update(&payload[29..]).unwrap();
        let streamed = state.finish().unwrap();
        let oneshot = verifier.profile().digest(payload).unwrap();
        assert_eq!(streamed, oneshot);
    }

    // Atlas UTF-8 profile rejects invalid UTF-8 bytes during streaming
    let atlas = ProfileDispatch::default()
        .resolve(HashProfile::AtlasChunkSha256Utf8)
        .unwrap();
    let mut state = atlas.start();
    let res = state.update(&[0xFF, 0xFE]).and_then(|()| state.finish());
    assert!(matches!(
        res,
        Err(IdShapeError::InvalidProfileParameters {
            profile: HashProfile::AtlasChunkSha256Utf8,
            ..
        })
    ));
}

#[test]
fn spec_table_hash_profile_dispatch_policy_and_verify() {
    let default_dispatch = ProfileDispatch::default();
    assert_eq!(default_dispatch.policy(), ParsePolicy::ALL);
    assert_eq!(
        default_dispatch.max_content_bytes(),
        DEFAULT_MAX_CONTENT_BYTES
    );
    assert!(default_dispatch.admits(HashProfile::RawBlake3_256));
    assert!(default_dispatch.admits(HashProfile::AtlasChunkSha256Utf8));

    // Restricted policy excludes AtlasChunkSha256Utf8
    let restricted = ProfileDispatch::new(ParsePolicy::only(HashProfile::RawBlake3_256), 16);
    assert!(restricted.admits(HashProfile::RawBlake3_256));
    assert!(!restricted.admits(HashProfile::AtlasChunkSha256Utf8));
    assert!(matches!(
        restricted.resolve(HashProfile::AtlasChunkSha256Utf8),
        Err(IdShapeError::UnsupportedProfile { .. })
    ));
    assert!(matches!(
        restricted.resolve_token("atlas-chunk-sha256-utf8"),
        Err(IdShapeError::UnsupportedProfile { .. })
    ));
    assert!(matches!(
        restricted.resolve_token("sha1-legacy"),
        Err(IdShapeError::UnsupportedProfile { .. })
    ));

    // verify_bytes & verify_content success, digest mismatch, and resource limit
    let data = b"hello world";
    let cid = ContentId::of_bytes(HashProfile::RawBlake3_256, data).unwrap();
    let v1 = restricted.verify_bytes(&cid, data).unwrap();
    assert_eq!(v1.profile, HashProfile::RawBlake3_256);
    assert_eq!(v1.bytes, data.len() as u64);

    let v2 = restricted.verify_content(&cid, Cursor::new(data)).unwrap();
    assert_eq!(v2.bytes, data.len() as u64);

    let mismatch = restricted.verify_bytes(&cid, b"tampered!").unwrap_err();
    assert!(!mismatch.is_io());
    assert_eq!(mismatch.rejection(), Some(&IdShapeError::DigestMismatch));

    let too_big = vec![b'a'; 17];
    let big_cid = ContentId::of_bytes(HashProfile::RawBlake3_256, &too_big).unwrap();
    let lim_err = restricted.verify_bytes(&big_cid, &too_big).unwrap_err();
    assert!(matches!(
        lim_err,
        VerifyError::Rejected(IdShapeError::ResourceLimit { .. })
    ));
}
