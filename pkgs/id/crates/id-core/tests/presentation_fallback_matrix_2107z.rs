//! Deterministic four-rung tagged-cell presentation fallback contract tests.
//!
//! Covers `id_core::presentation_fallback`: rung step-down (`Rich` -> `Static`
//! -> `Tileset` -> `Glyph`), deterministic `dropped_tags` and multiset-aware
//! `dropped_filters` diagnostics, and candidate validation error paths.

use std::collections::BTreeSet;

use id_core::presentation_asset::{AssetRef, FilterRef};
use id_core::presentation_fallback::{FallbackCandidate, FallbackError, FallbackPlan, RenderedArt};
use id_core::presentation_policy::{Glyph, Rung};

fn tags(items: &[&str]) -> BTreeSet<String> {
    items.iter().map(|s| (*s).to_owned()).collect()
}

fn parse_asset(raw: &str) -> Result<AssetRef, String> {
    raw.parse::<AssetRef>()
        .map_err(|err| format!("invalid asset {raw}: {err:?}"))
}

fn parse_filter(raw: &str) -> Result<FilterRef, String> {
    raw.parse::<FilterRef>()
        .map_err(|err| format!("invalid filter {raw}: {err:?}"))
}

#[test]
fn resolves_each_rung_and_reports_exact_dropped_tags_and_duplicate_filters() -> Result<(), String> {
    let sparkle = parse_filter("fx/sparkle@1")?;
    let tint = parse_filter("fx/tint@1")?;
    let source_tags = tags(&["sys.color.blue", "world.cape", "sys.sparkle"]);
    let source_filters = vec![sparkle.clone(), tint.clone(), sparkle.clone()];

    let glyph = FallbackCandidate::glyph("C", tags(&["world.cape"]), vec![])
        .map_err(|err| format!("glyph failed: {err:?}"))?;

    let plan = FallbackPlan {
        rich: Some(FallbackCandidate::asset(
            parse_asset("hero@1")?,
            source_tags.clone(),
            source_filters.clone(),
        )),
        static_substitute: Some(FallbackCandidate::asset(
            parse_asset("hero-static@1")?,
            tags(&["sys.color.blue", "world.cape"]),
            vec![sparkle.clone()],
        )),
        tileset: Some(FallbackCandidate::asset(
            parse_asset("tiles.hero@1")?,
            tags(&["world.cape"]),
            vec![],
        )),
        glyph,
    };

    let rich = plan
        .resolve(Rung::Rich, &source_tags, &source_filters)
        .map_err(|err| format!("rich resolve failed: {err:?}"))?;
    assert_eq!(rich.rung, Rung::Rich);
    assert!(rich.dropped_tags.is_empty());
    assert!(rich.dropped_filters.is_empty());

    let static_res = plan
        .resolve(Rung::Static, &source_tags, &source_filters)
        .map_err(|err| format!("static resolve failed: {err:?}"))?;
    assert_eq!(static_res.rung, Rung::Static);
    assert_eq!(static_res.dropped_tags, vec!["sys.sparkle".to_owned()]);
    assert_eq!(
        static_res.dropped_filters,
        vec![tint.clone(), sparkle.clone()]
    );

    let tileset_res = plan
        .resolve(Rung::Tileset, &source_tags, &source_filters)
        .map_err(|err| format!("tileset resolve failed: {err:?}"))?;
    assert_eq!(tileset_res.rung, Rung::Tileset);
    assert_eq!(
        tileset_res.dropped_tags,
        vec!["sys.color.blue".to_owned(), "sys.sparkle".to_owned()]
    );
    assert_eq!(tileset_res.dropped_filters, source_filters);

    let glyph_res = plan
        .resolve(Rung::Glyph, &source_tags, &source_filters)
        .map_err(|err| format!("glyph resolve failed: {err:?}"))?;
    assert_eq!(glyph_res.rung, Rung::Glyph);
    assert!(matches!(glyph_res.art, RenderedArt::Glyph(_)));
    assert_eq!(
        glyph_res.dropped_tags,
        vec!["sys.color.blue".to_owned(), "sys.sparkle".to_owned()]
    );
    assert_eq!(glyph_res.dropped_filters, source_filters);
    Ok(())
}

#[test]
fn skips_absent_richer_rungs_and_falls_back_to_mandatory_glyph() -> Result<(), String> {
    let source_tags = tags(&["world.door"]);
    let glyph = FallbackCandidate::glyph("+", BTreeSet::new(), vec![])
        .map_err(|err| format!("glyph failed: {err:?}"))?;
    let plan = FallbackPlan {
        rich: None,
        static_substitute: None,
        tileset: None,
        glyph,
    };

    let resolved = plan
        .resolve(Rung::Rich, &source_tags, &[])
        .map_err(|err| format!("fallback resolve failed: {err:?}"))?;
    assert_eq!(resolved.rung, Rung::Glyph);
    assert_eq!(resolved.dropped_tags, vec!["world.door".to_owned()]);
    assert!(resolved.dropped_filters.is_empty());
    Ok(())
}

#[test]
fn rejects_blank_unknown_or_invalid_glyph_and_mismatched_output_kinds() -> Result<(), String> {
    assert!(matches!(
        FallbackCandidate::glyph("?", BTreeSet::new(), vec![]),
        Err(FallbackError::BlankOrUnknownGlyph(_))
    ));
    assert!(matches!(
        FallbackCandidate::glyph("   ", BTreeSet::new(), vec![]),
        Err(FallbackError::BlankOrUnknownGlyph(_))
    ));
    assert!(matches!(
        FallbackCandidate::glyph("", BTreeSet::new(), vec![]),
        Err(FallbackError::InvalidGlyph(_))
    ));

    let valid_glyph = Glyph::new("G").map_err(|err| format!("glyph new failed: {err:?}"))?;
    let wrong_rich = FallbackPlan {
        rich: Some(FallbackCandidate {
            art: RenderedArt::Glyph(valid_glyph),
            retained_tags: BTreeSet::new(),
            retained_filters: vec![],
        }),
        static_substitute: None,
        tileset: None,
        glyph: FallbackCandidate::glyph("G", BTreeSet::new(), vec![])
            .map_err(|err| format!("glyph failed: {err:?}"))?,
    };
    assert_eq!(
        wrong_rich.resolve(Rung::Rich, &BTreeSet::new(), &[]),
        Err(FallbackError::WrongOutputKind(Rung::Rich))
    );

    let wrong_glyph = FallbackPlan {
        rich: None,
        static_substitute: None,
        tileset: None,
        glyph: FallbackCandidate::asset(parse_asset("hero@1")?, BTreeSet::new(), vec![]),
    };
    assert_eq!(
        wrong_glyph.resolve(Rung::Glyph, &BTreeSet::new(), &[]),
        Err(FallbackError::WrongOutputKind(Rung::Glyph))
    );
    Ok(())
}

#[test]
fn rejects_unknown_tags_and_overclaimed_filter_occurrences() -> Result<(), String> {
    let sparkle = parse_filter("fx/sparkle@1")?;
    let source_tags = tags(&["world.cape"]);
    let source_filters = vec![sparkle.clone()];

    let bad_tag_plan = FallbackPlan {
        rich: Some(FallbackCandidate::asset(
            parse_asset("hero@1")?,
            tags(&["world.cape", "invented.tag"]),
            vec![],
        )),
        static_substitute: None,
        tileset: None,
        glyph: FallbackCandidate::glyph("C", BTreeSet::new(), vec![])
            .map_err(|err| format!("glyph failed: {err:?}"))?,
    };
    assert_eq!(
        bad_tag_plan.resolve(Rung::Rich, &source_tags, &source_filters),
        Err(FallbackError::AddsUnknownTag("invented.tag".to_owned()))
    );

    let bad_filter_plan = FallbackPlan {
        rich: Some(FallbackCandidate::asset(
            parse_asset("hero@1")?,
            source_tags.clone(),
            vec![sparkle.clone(), sparkle.clone()],
        )),
        static_substitute: None,
        tileset: None,
        glyph: FallbackCandidate::glyph("C", BTreeSet::new(), vec![])
            .map_err(|err| format!("glyph failed: {err:?}"))?,
    };
    assert_eq!(
        bad_filter_plan.resolve(Rung::Rich, &source_tags, &source_filters),
        Err(FallbackError::AddsUnknownFilter(sparkle))
    );
    Ok(())
}
