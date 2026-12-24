//! Integration oracle verifying that placing `RenderedArt::Glyph` in the
//! `rich` slot fails `resolve` with `FallbackError::WrongOutputKind(Rung::Rich)`.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeSet;

use id_core::presentation_fallback::{FallbackCandidate, FallbackError, FallbackPlan};
use id_core::presentation_policy::Rung;

#[test]
fn glyph_candidate_in_rich_slot_is_rejected() {
    let glyph = FallbackCandidate::glyph("G", BTreeSet::new(), Vec::new()).expect("glyph");
    let plan = FallbackPlan {
        rich: Some(glyph.clone()),
        static_substitute: None,
        tileset: None,
        glyph,
    };
    assert_eq!(
        plan.resolve(Rung::Rich, &BTreeSet::new(), &[]),
        Err(FallbackError::WrongOutputKind(Rung::Rich))
    );
}
