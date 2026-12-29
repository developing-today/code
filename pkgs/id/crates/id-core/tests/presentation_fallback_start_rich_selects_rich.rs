//! Integration oracle verifying that `FallbackPlan::resolve(Rung::Rich, ...)`
//! selects `Rung::Rich` with empty dropped tags and dropped filters.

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
fn resolve_from_rich_selects_rich_with_no_dropped_semantics() {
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
        .resolve(Rung::Rich, &tags, &filters)
        .expect("resolve rich");
    assert_eq!(resolved.rung, Rung::Rich);
    assert_eq!(resolved.art, RenderedArt::Asset(parse_asset("hero@1")));
    assert_eq!(resolved.dropped_tags, [] as [std::string::String; 0]);
    assert_eq!(
        resolved.dropped_filters,
        [] as [id_core::presentation_asset::FilterRef; 0]
    );
}
