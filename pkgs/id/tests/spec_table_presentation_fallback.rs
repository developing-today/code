#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

//! Spec-derived test table for `id_core::presentation_fallback` (Refs #20793, #20785).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeSet;

use id_core::presentation_asset::{AssetRef, FilterRef};
use id_core::presentation_fallback::{FallbackCandidate, FallbackError, FallbackPlan, RenderedArt};
use id_core::presentation_policy::{Glyph, Rung};

fn asset(s: &str) -> AssetRef {
    s.parse().expect("valid AssetRef")
}

fn filter(s: &str) -> FilterRef {
    s.parse().expect("valid FilterRef")
}

fn tags(items: &[&str]) -> BTreeSet<String> {
    items.iter().map(|s| (*s).to_owned()).collect()
}

#[test]
fn presentation_fallback_glyph_constructor_table() {
    let invalid_glyphs: &[&str] = &["", " ", "?", "\t"];
    for &g in invalid_glyphs {
        assert!(
            FallbackCandidate::glyph(g, BTreeSet::new(), vec![]).is_err(),
            "glyph {g:?} must be rejected"
        );
    }

    let valid_glyphs: &[&str] = &["@", "C", "#", "W"];
    for &g in valid_glyphs {
        let cand = FallbackCandidate::glyph(g, BTreeSet::new(), vec![]).expect("valid glyph");
        assert_eq!(cand.art, RenderedArt::Glyph(Glyph::new(g).expect("glyph")));
    }
}

#[test]
fn presentation_fallback_rung_selection_and_loss_table() {
    let f_glow = filter("fx/glow@1");
    let f_tint = filter("fx/tint@1");

    let source_tags = tags(&["sys.color.blue", "sys.effect.glow", "world.cape"]);
    let source_filters = vec![f_glow.clone(), f_glow.clone(), f_tint.clone()];

    let plan = FallbackPlan {
        rich: Some(FallbackCandidate::asset(
            asset("cape-rich@1"),
            tags(&["sys.color.blue", "sys.effect.glow", "world.cape"]),
            vec![f_glow.clone(), f_glow.clone(), f_tint.clone()],
        )),
        static_substitute: Some(FallbackCandidate::asset(
            asset("cape-static@1"),
            tags(&["sys.color.blue", "world.cape"]),
            vec![f_glow.clone()],
        )),
        tileset: None,
        glyph: FallbackCandidate::glyph("C", tags(&["world.cape"]), vec![]).expect("glyph"),
    };

    // Rich retains all tags and filters.
    let r_rich = plan
        .resolve(Rung::Rich, &source_tags, &source_filters)
        .expect("rich");
    assert_eq!(r_rich.rung, Rung::Rich);
    assert!(r_rich.dropped_tags.is_empty());
    assert!(r_rich.dropped_filters.is_empty());

    // Static drops 1 tag and 2 filter occurrences (one f_glow + one f_tint).
    let r_static = plan
        .resolve(Rung::Static, &source_tags, &source_filters)
        .expect("static");
    assert_eq!(r_static.rung, Rung::Static);
    assert_eq!(r_static.dropped_tags, vec!["sys.effect.glow".to_owned()]);
    assert_eq!(
        r_static.dropped_filters,
        vec![f_glow.clone(), f_tint.clone()]
    );

    // Missing tileset steps down to mandatory glyph.
    let r_tile = plan
        .resolve(Rung::Tileset, &source_tags, &source_filters)
        .expect("tileset falls to glyph");
    assert_eq!(r_tile.rung, Rung::Glyph);
    assert_eq!(
        r_tile.dropped_tags,
        vec!["sys.color.blue".to_owned(), "sys.effect.glow".to_owned()]
    );
    assert_eq!(r_tile.dropped_filters, source_filters);
}

#[test]
fn presentation_fallback_validation_error_table() {
    let f_glow = filter("fx/glow@1");
    let f_extra = filter("fx/extra@1");
    let source_tags = tags(&["a"]);
    let source_filters = vec![f_glow.clone()];

    // Wrong output kind: Glyph placed on Rich rung.
    let wrong_kind = FallbackPlan {
        rich: Some(FallbackCandidate::glyph("C", BTreeSet::new(), vec![]).expect("glyph")),
        static_substitute: None,
        tileset: None,
        glyph: FallbackCandidate::glyph("C", BTreeSet::new(), vec![]).expect("glyph"),
    };
    assert_eq!(
        wrong_kind.resolve(Rung::Rich, &source_tags, &source_filters),
        Err(FallbackError::WrongOutputKind(Rung::Rich))
    );

    // Adds unknown tag not present in source_tags.
    let unknown_tag = FallbackPlan {
        rich: Some(FallbackCandidate::asset(
            asset("a@1"),
            tags(&["a", "invented.tag"]),
            vec![],
        )),
        static_substitute: None,
        tileset: None,
        glyph: FallbackCandidate::glyph("C", BTreeSet::new(), vec![]).expect("glyph"),
    };
    assert_eq!(
        unknown_tag.resolve(Rung::Rich, &source_tags, &source_filters),
        Err(FallbackError::AddsUnknownTag("invented.tag".to_owned()))
    );

    // Adds unknown filter not present in source_filters.
    let unknown_filter = FallbackPlan {
        rich: Some(FallbackCandidate::asset(
            asset("a@1"),
            tags(&["a"]),
            vec![f_extra.clone()],
        )),
        static_substitute: None,
        tileset: None,
        glyph: FallbackCandidate::glyph("C", BTreeSet::new(), vec![]).expect("glyph"),
    };
    assert_eq!(
        unknown_filter.resolve(Rung::Rich, &source_tags, &source_filters),
        Err(FallbackError::AddsUnknownFilter(f_extra))
    );

    // Retains more occurrences of a filter than source_filters contains.
    let extra_multiplicity = FallbackPlan {
        rich: Some(FallbackCandidate::asset(
            asset("a@1"),
            tags(&["a"]),
            vec![f_glow.clone(), f_glow.clone()],
        )),
        static_substitute: None,
        tileset: None,
        glyph: FallbackCandidate::glyph("C", BTreeSet::new(), vec![]).expect("glyph"),
    };
    assert_eq!(
        extra_multiplicity.resolve(Rung::Rich, &source_tags, &source_filters),
        Err(FallbackError::AddsUnknownFilter(f_glow))
    );

    // Bypassed constructor with "?" glyph rejected during resolve.
    let bad_glyph = FallbackPlan {
        rich: None,
        static_substitute: None,
        tileset: None,
        glyph: FallbackCandidate {
            art: RenderedArt::Glyph(Glyph::new("?").expect("raw glyph")),
            retained_tags: BTreeSet::new(),
            retained_filters: vec![],
        },
    };
    assert_eq!(
        bad_glyph.resolve(Rung::Rich, &source_tags, &source_filters),
        Err(FallbackError::BlankOrUnknownGlyph("?".to_owned()))
    );
}
