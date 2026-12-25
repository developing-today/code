#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeSet;

use id_core::presentation_fallback::{FallbackCandidate, FallbackError, FallbackPlan, RenderedArt};
use id_core::presentation_policy::{Glyph, Rung};

fn glyph_cand(ch: &str) -> FallbackCandidate {
    FallbackCandidate::glyph(ch, BTreeSet::new(), vec![]).unwrap()
}

fn asset_cand(name: &str) -> FallbackCandidate {
    FallbackCandidate::asset(name.parse().unwrap(), BTreeSet::new(), vec![])
}

#[test]
fn mismatched_art_kind_on_selected_rung_returns_wrong_output_kind() {
    let bad_rich = FallbackPlan {
        rich: Some(glyph_cand("R")),
        static_substitute: Some(asset_cand("s@1")),
        tileset: None,
        glyph: glyph_cand("G"),
    };
    assert_eq!(
        bad_rich
            .resolve(Rung::Rich, &BTreeSet::new(), &[])
            .unwrap_err(),
        FallbackError::WrongOutputKind(Rung::Rich)
    );
    // Starting below Rich skips the invalid Rich candidate cleanly.
    let ok = bad_rich
        .resolve(Rung::Static, &BTreeSet::new(), &[])
        .unwrap();
    assert_eq!(ok.rung, Rung::Static);

    let bad_static = FallbackPlan {
        rich: None,
        static_substitute: Some(glyph_cand("S")),
        tileset: None,
        glyph: glyph_cand("G"),
    };
    assert_eq!(
        bad_static
            .resolve(Rung::Rich, &BTreeSet::new(), &[])
            .unwrap_err(),
        FallbackError::WrongOutputKind(Rung::Static)
    );

    let bad_tileset = FallbackPlan {
        rich: None,
        static_substitute: None,
        tileset: Some(glyph_cand("T")),
        glyph: glyph_cand("G"),
    };
    assert_eq!(
        bad_tileset
            .resolve(Rung::Rich, &BTreeSet::new(), &[])
            .unwrap_err(),
        FallbackError::WrongOutputKind(Rung::Tileset)
    );

    let bad_glyph = FallbackPlan {
        rich: None,
        static_substitute: None,
        tileset: None,
        glyph: FallbackCandidate {
            art: RenderedArt::Asset("oops@1".parse().unwrap()),
            retained_tags: BTreeSet::new(),
            retained_filters: vec![],
        },
    };
    assert_eq!(
        bad_glyph
            .resolve(Rung::Glyph, &BTreeSet::new(), &[])
            .unwrap_err(),
        FallbackError::WrongOutputKind(Rung::Glyph)
    );
    let _ = Glyph::new("G").unwrap();
}
