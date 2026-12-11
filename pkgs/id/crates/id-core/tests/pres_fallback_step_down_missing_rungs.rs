#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeSet;

use id_core::presentation_fallback::{FallbackCandidate, FallbackPlan, RenderedArt};
use id_core::presentation_policy::{Glyph, Rung};

#[test]
fn missing_intermediate_rungs_step_down_to_next_available() {
    let skip_to_tileset = FallbackPlan {
        rich: None,
        static_substitute: None,
        tileset: Some(FallbackCandidate::asset(
            "tile@1".parse().unwrap(),
            BTreeSet::new(),
            Vec::new(),
        )),
        glyph: FallbackCandidate::glyph("T", BTreeSet::new(), Vec::new()).unwrap(),
    };
    let resolved = skip_to_tileset
        .resolve(Rung::Rich, &BTreeSet::new(), &[])
        .unwrap();
    assert_eq!(resolved.rung, Rung::Tileset);

    let glyph_only = FallbackPlan {
        rich: None,
        static_substitute: None,
        tileset: None,
        glyph: FallbackCandidate::glyph("G", BTreeSet::new(), Vec::new()).unwrap(),
    };
    let resolved = glyph_only
        .resolve(Rung::Static, &BTreeSet::new(), &[])
        .unwrap();
    assert_eq!(resolved.rung, Rung::Glyph);
    assert_eq!(resolved.art, RenderedArt::Glyph(Glyph::new("G").unwrap()));
}
