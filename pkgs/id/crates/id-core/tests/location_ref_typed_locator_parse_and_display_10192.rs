//! ABI.md drift audit (2026-12-28T17:26:53Z, base 7df6d8aba4ec, Refs #20792, Refs #20785):
//! Pure Rust integration test exercising `pkgs/id/crates/id-core/src/location_ref.rs`.
//! Contains zero `extern "C"`, `#[no_mangle]`, `roc_fx_*`, or `#[repr(C)]` FFI symbols;
//! no drift against `pkgs/id/examples/roc-world/ABI.md` or `pkgs/id/examples/roc-web-wasm/ABI.md`.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::str::FromStr;

use id_core::location_ref::{LocatorKind, TypedLocator};

#[test]
fn tagged_text_roundtrips_via_parse_tagged_from_str_and_display() {
    let cases = [
        ("r2/acct/bkt/dir/sub/obj.bin", LocatorKind::R2, "r2"),
        (
            "laptop/devbox/home/user/doc.md",
            LocatorKind::Laptop,
            "laptop",
        ),
        (
            "drive/user-a/file-42/https://drive.example.org/file/d/file-42",
            LocatorKind::Drive,
            "drive",
        ),
    ];

    for (raw, expected_kind, expected_tag) in cases {
        let parsed = TypedLocator::parse_tagged(raw).unwrap();
        assert_eq!(parsed.kind(), expected_kind);
        assert_eq!(parsed.kind().tag(), expected_tag);
        assert_eq!(parsed.kind().to_string(), expected_tag);
        assert_eq!(parsed.to_tagged_string(), raw);
        assert_eq!(parsed.to_string(), raw);
        assert_eq!(TypedLocator::from_str(raw).unwrap(), parsed);
    }
}
