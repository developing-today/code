#![allow(clippy::unwrap_used, clippy::expect_used)]
//! ABI.md drift audit (Run 20270101-072435, base 20e737cd579b):
//! Pure Rust `id-core` integration test for `ProfileDispatch::verify_bytes`
//! (`HashProfile::AtlasChunkSha256Utf8`); no `extern "C"`, `#[no_mangle]`,
//! or Roc host/WASM linear-memory FFI surface is exercised or exposed here.
//! Verified against `pkgs/id/examples/roc-world/ABI.md`,
//! `pkgs/id/examples/roc-world/platform.roc`,
//! `pkgs/id/examples/roc-web-wasm/ABI.md`,
//! `pkgs/id/examples/roc-web-wasm/platform.roc`, and
//! `pkgs/id/examples/roc-stdio/platform.roc` (0 ABI drift; Refs #20792, #20785).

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
