//! Integration oracle verifying that `FallbackPlan::resolve(Rung::Static, ...)`
//! skips `Rich` and reports dropped filter occurrences deterministically.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeSet;

use id_core::presentation_asset::{AssetRef, FilterRef};
use id_core::presentation_fallback::{FallbackCandidate, FallbackPlan, RenderedArt};
use id_core::presentation_policy::Rung;

fn parse_asset(s: &str) -> AssetRef {
    s.parse().expect("valid asset ref")
}

fn parse_filter(s: &str) -> FilterRef {
    s.parse().expect("valid filter ref")
}

fn asset_candidate(id: &str, tags: &[&str], filters: &[&str]) -> FallbackCandidate {
    FallbackCandidate::asset(
        parse_asset(id),
        tags.iter().map(|t| (*t).to_owned()).collect(),
        filters.iter().map(|f| parse_filter(f)).collect(),
    )
}

fn full_plan() -> FallbackPlan {
    FallbackPlan {
        rich: Some(asset_candidate(
            "hero@1",
            &[
                "sys.color.blue",
                "world.appearance.cape",
                "sys.effect.sparkle",
            ],
            &["fx/sparkle@1"],
        )),
        static_substitute: Some(asset_candidate(
            "hero-static@1",
            &[
                "sys.color.blue",
                "world.appearance.cape",
                "sys.effect.sparkle",
            ],
            &[],
        )),
        tileset: Some(asset_candidate(
            "tiles.blue-cape@1",
            &["sys.color.blue", "world.appearance.cape"],
            &[],
        )),
        glyph: FallbackCandidate::glyph("C", BTreeSet::new(), Vec::new()).expect("valid glyph"),
    }
}

#[test]
fn resolve_from_static_selects_static_and_reports_dropped_filters() {
    let plan = full_plan();
    let tags: BTreeSet<String> = [
        "sys.color.blue",
        "world.appearance.cape",
        "sys.effect.sparkle",
    ]
    .into_iter()
    .map(str::to_owned)
    .collect();
    let filters = vec![parse_filter("fx/sparkle@1")];

    let resolved = plan
        .resolve(Rung::Static, &tags, &filters)
        .expect("resolve static");
    assert_eq!(resolved.rung, Rung::Static);
    assert_eq!(
        resolved.art,
        RenderedArt::Asset(parse_asset("hero-static@1"))
    );
    assert_eq!(resolved.dropped_tags, [] as [std::string::String; 0]);
    assert_eq!(resolved.dropped_filters, filters);
}
