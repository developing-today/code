#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeSet;

use id_core::presentation_asset::{AssetRef, FilterRef};
use id_core::presentation_fallback::{FallbackCandidate, FallbackError, RenderedArt};
use id_core::presentation_policy::{Glyph, MAX_GLYPH_BYTES, PolicyError};

#[test]
fn asset_and_glyph_constructors_preserve_fields() {
    let a: AssetRef = "hero@1".parse().unwrap();
    let f: FilterRef = "tint@1".parse().unwrap();
    let tags: BTreeSet<String> = std::iter::once("sys.color.blue".to_owned()).collect();

    let c_asset = FallbackCandidate::asset(a.clone(), tags.clone(), vec![f.clone()]);
    assert_eq!(c_asset.art, RenderedArt::Asset(a));
    assert_eq!(c_asset.retained_tags, tags);
    assert_eq!(c_asset.retained_filters, vec![f]);

    let exact = "X".repeat(MAX_GLYPH_BYTES);
    let c_glyph = FallbackCandidate::glyph(&exact, BTreeSet::new(), vec![]).unwrap();
    assert_eq!(c_glyph.art, RenderedArt::Glyph(Glyph::new(&exact).unwrap()));
}

#[test]
fn glyph_constructor_rejects_invalid_blank_and_unknown_markers() {
    let over = "X".repeat(MAX_GLYPH_BYTES + 1);
    assert_eq!(
        FallbackCandidate::glyph("", BTreeSet::new(), vec![]).unwrap_err(),
        FallbackError::InvalidGlyph(PolicyError::InvalidGlyph(String::new()))
    );
    assert_eq!(
        FallbackCandidate::glyph(&over, BTreeSet::new(), vec![]).unwrap_err(),
        FallbackError::InvalidGlyph(PolicyError::InvalidGlyph(over))
    );
    assert!(matches!(
        FallbackCandidate::glyph("\u{0007}", BTreeSet::new(), vec![]).unwrap_err(),
        FallbackError::InvalidGlyph(PolicyError::InvalidGlyph(_))
    ));
    for bad in [" ", "   ", "?"] {
        assert_eq!(
            FallbackCandidate::glyph(bad, BTreeSet::new(), vec![]).unwrap_err(),
            FallbackError::BlankOrUnknownGlyph(bad.to_owned())
        );
    }
}
