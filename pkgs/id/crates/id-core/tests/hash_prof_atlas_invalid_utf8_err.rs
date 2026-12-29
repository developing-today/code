//! ABI.md drift-audit note (Run 133, 2026-12-27T18:29:45Z, Refs #20792, Refs #20785).
//! Audited against pkgs/id/examples/roc-world/ABI.md, pkgs/id/examples/roc-web-wasm/ABI.md,
//! and Roc platform bindings (roc-world, roc-web-wasm, roc-stdio).
//! Scope: pure safe Rust hash-profile UTF-8 rejection test (ProfileDispatch, ContentId,
//! HashProfile::AtlasChunkSha256Utf8); zero unsafe, zero FFI exports, zero Roc ABI shims.
//! Drift status: none observed at base commit 5573de5ddbcc31c32f4de5697f1e1aaa8762d8d4.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_core::hash_profile::ProfileDispatch;
use id_core::id_shape::{ContentId, HashProfile, IdShapeError};

#[test]
fn atlas_verify_rejects_invalid_utf8_as_invalid_profile_parameters() {
    let id = ContentId::new(HashProfile::AtlasChunkSha256Utf8, [0x11_u8; 32]);
    let err = ProfileDispatch::default()
        .verify_bytes(&id, &[0xff, 0xfe])
        .unwrap_err();
    assert!(matches!(
        err.rejection(),
        Some(IdShapeError::InvalidProfileParameters {
            profile: HashProfile::AtlasChunkSha256Utf8,
            ..
        })
    ));
}
