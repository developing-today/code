//! Integration oracle verifying that when all optional asset rungs are `None`,
//! `FallbackPlan::resolve(Rung::Rich, ...)` always terminates at `Rung::Glyph`.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeSet;

use id_core::presentation_fallback::{FallbackCandidate, FallbackPlan, RenderedArt};
use id_core::presentation_policy::{Glyph, Rung};

#[test]
fn all_optional_rungs_absent_resolves_to_glyph() {
    let plan = FallbackPlan {
        rich: None,
        static_substitute: None,
        tileset: None,
        glyph: FallbackCandidate::glyph("@", BTreeSet::new(), Vec::new()).expect("valid glyph"),
    };
    let resolved = plan
        .resolve(Rung::Rich, &BTreeSet::new(), &[])
        .expect("resolve to glyph");
    assert_eq!(resolved.rung, Rung::Glyph);
    assert_eq!(
        resolved.art,
        RenderedArt::Glyph(Glyph::new("@").expect("glyph"))
    );
}
