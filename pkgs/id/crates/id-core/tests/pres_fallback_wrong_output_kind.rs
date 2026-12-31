#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! ABI drift-audit scope (Run 226, 2026-12-31T15:33:27Z):
//! Audited against `pkgs/id/examples/roc-world/ABI.md`, `pkgs/id/examples/roc-world/platform.roc`,
//! `pkgs/id/examples/roc-web-wasm/ABI.md`, `pkgs/id/examples/roc-web-wasm/platform.roc`, and
//! `pkgs/id/examples/roc-stdio/platform.roc` at `e6ec26c61d3f`.
//! This file is a pure Rust `id-core` presentation-fallback output-kind validation test suite with no FFI exports,
//! host shims, or Roc platform bindings; zero ABI drift found (Refs #20792, Refs #20785).

use std::collections::BTreeSet;

use id_core::presentation_fallback::{FallbackCandidate, FallbackError, FallbackPlan};
use id_core::presentation_policy::Rung;

#[test]
fn wrong_output_kind_on_rich_or_glyph_rung_is_rejected() {
    let glyph_in_rich = FallbackPlan {
        rich: Some(FallbackCandidate::glyph("A", BTreeSet::new(), Vec::new()).unwrap()),
        static_substitute: None,
        tileset: None,
        glyph: FallbackCandidate::glyph("G", BTreeSet::new(), Vec::new()).unwrap(),
    };
    assert_eq!(
        glyph_in_rich.resolve(Rung::Rich, &BTreeSet::new(), &[]),
        Err(FallbackError::WrongOutputKind(Rung::Rich))
    );

    let asset_in_glyph = FallbackPlan {
        rich: None,
        static_substitute: None,
        tileset: None,
        glyph: FallbackCandidate::asset("hero@1".parse().unwrap(), BTreeSet::new(), Vec::new()),
    };
    assert_eq!(
        asset_in_glyph.resolve(Rung::Glyph, &BTreeSet::new(), &[]),
        Err(FallbackError::WrongOutputKind(Rung::Glyph))
    );
}
