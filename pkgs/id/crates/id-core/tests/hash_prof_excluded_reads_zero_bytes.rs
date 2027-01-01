//! ABI boundary note (Refs #20792, Refs #20785): This host-side integration
//! test executes strictly above the Roc guest ABI boundaries documented in
//! `pkgs/id/examples/roc-world/ABI.md` (`pkgs/id/examples/roc-world/platform.roc`),
//! `pkgs/id/examples/roc-web-wasm/ABI.md` (`pkgs/id/examples/roc-web-wasm/platform.roc`),
//! and `pkgs/id/examples/roc-stdio/platform.roc`; it defines no `extern "C"`,
//! `roc_fx_*`, or `#[no_mangle]` FFI exports.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::io::{self, Read};

use id_core::hash_profile::{DEFAULT_MAX_CONTENT_BYTES, ProfileDispatch};
use id_core::id_shape::{ContentId, HashProfile, IdShapeError, ParsePolicy};

struct PanicReader;

impl Read for PanicReader {
    fn read(&mut self, _buf: &mut [u8]) -> io::Result<usize> {
        Err(io::Error::other(
            "reader must not be touched for excluded profile",
        ))
    }
}

#[test]
fn verify_content_does_not_read_stream_when_profile_excluded() {
    let id = ContentId::of_bytes(HashProfile::AtlasChunkSha256Utf8, b"ok").unwrap();
    let dispatch = ProfileDispatch::new(
        ParsePolicy::only(HashProfile::RawBlake3_256),
        DEFAULT_MAX_CONTENT_BYTES,
    );
    let err = dispatch.verify_content(&id, PanicReader).unwrap_err();
    assert!(matches!(
        err.rejection(),
        Some(IdShapeError::UnsupportedProfile { .. })
    ));
}
