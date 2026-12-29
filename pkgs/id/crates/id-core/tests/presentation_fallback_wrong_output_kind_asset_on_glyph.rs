//! Integration oracle verifying that placing `RenderedArt::Asset` in the
//! `glyph` slot fails `resolve` with `FallbackError::WrongOutputKind(Rung::Glyph)`.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeSet;

use id_core::presentation_asset::AssetRef;
use id_core::presentation_fallback::{FallbackCandidate, FallbackError, FallbackPlan};
use id_core::presentation_policy::Rung;

#[test]
fn asset_candidate_in_glyph_slot_is_rejected() {
    let asset: AssetRef = "sprite@1".parse().expect("asset ref");
    let plan = FallbackPlan {
        rich: None,
        static_substitute: None,
        tileset: None,
        glyph: FallbackCandidate::asset(asset, BTreeSet::new(), Vec::new()),
    };
    assert_eq!(
        plan.resolve(Rung::Glyph, &BTreeSet::new(), &[]),
        Err(FallbackError::WrongOutputKind(Rung::Glyph))
    );
}
