//! Integration oracle verifying that blank and `?` glyphs are rejected both
//! by `FallbackCandidate::glyph` and by `FallbackPlan::resolve`.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeSet;

use id_core::presentation_fallback::{FallbackCandidate, FallbackError, FallbackPlan, RenderedArt};
use id_core::presentation_policy::{Glyph, Rung};

#[test]
fn blank_and_unknown_glyphs_are_rejected_at_constructor_and_resolve() {
    assert!(FallbackCandidate::glyph("", BTreeSet::new(), Vec::new()).is_err());
    assert_eq!(
        FallbackCandidate::glyph(" ", BTreeSet::new(), Vec::new()),
        Err(FallbackError::BlankOrUnknownGlyph(String::from(" ")))
    );
    assert_eq!(
        FallbackCandidate::glyph("?", BTreeSet::new(), Vec::new()),
        Err(FallbackError::BlankOrUnknownGlyph(String::from("?")))
    );

    let bypassed = FallbackPlan {
        rich: None,
        static_substitute: None,
        tileset: None,
        glyph: FallbackCandidate {
            art: RenderedArt::Glyph(Glyph::new("?").expect("raw glyph")),
            retained_tags: BTreeSet::new(),
            retained_filters: Vec::new(),
        },
    };
    assert_eq!(
        bypassed.resolve(Rung::Rich, &BTreeSet::new(), &[]),
        Err(FallbackError::BlankOrUnknownGlyph(String::from("?")))
    );
}
