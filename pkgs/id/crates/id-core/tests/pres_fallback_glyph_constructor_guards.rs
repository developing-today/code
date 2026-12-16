#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeSet;

use id_core::presentation_fallback::{FallbackCandidate, FallbackError, RenderedArt};
use id_core::presentation_policy::{Glyph, PolicyError};

#[test]
fn glyph_constructor_rejects_invalid_blank_and_unknown_markers() {
    assert_eq!(
        FallbackCandidate::glyph("", BTreeSet::new(), Vec::new()),
        Err(FallbackError::InvalidGlyph(PolicyError::InvalidGlyph(
            String::new()
        )))
    );
    assert_eq!(
        FallbackCandidate::glyph("   ", BTreeSet::new(), Vec::new()),
        Err(FallbackError::BlankOrUnknownGlyph("   ".to_owned()))
    );
    assert_eq!(
        FallbackCandidate::glyph("?", BTreeSet::new(), Vec::new()),
        Err(FallbackError::BlankOrUnknownGlyph("?".to_owned()))
    );

    let ok = FallbackCandidate::glyph("♣", BTreeSet::new(), Vec::new()).unwrap();
    assert_eq!(ok.art, RenderedArt::Glyph(Glyph::new("♣").unwrap()));
}
