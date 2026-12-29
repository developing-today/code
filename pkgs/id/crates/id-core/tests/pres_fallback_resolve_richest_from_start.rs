#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeSet;

use id_core::presentation_asset::FilterRef;
use id_core::presentation_fallback::{FallbackCandidate, FallbackPlan, RenderedArt};
use id_core::presentation_policy::Rung;

fn tags(items: &[&str]) -> BTreeSet<String> {
    items.iter().map(|s| (*s).to_owned()).collect()
}

fn filters(items: &[&str]) -> Vec<FilterRef> {
    items.iter().map(|s| s.parse().unwrap()).collect()
}

#[test]
fn resolve_honors_each_start_at_rung_when_available() {
    let plan = FallbackPlan {
        rich: Some(FallbackCandidate::asset(
            "hero@1".parse().unwrap(),
            tags(&["color", "cape"]),
            filters(&["tint@1"]),
        )),
        static_substitute: Some(FallbackCandidate::asset(
            "hero-static@1".parse().unwrap(),
            tags(&["color", "cape"]),
            Vec::new(),
        )),
        tileset: Some(FallbackCandidate::asset(
            "tile@1".parse().unwrap(),
            tags(&["color"]),
            Vec::new(),
        )),
        glyph: FallbackCandidate::glyph("H", BTreeSet::new(), Vec::new()).unwrap(),
    };

    let src_tags = tags(&["color", "cape"]);
    let src_filters = filters(&["tint@1"]);

    let r = plan.resolve(Rung::Rich, &src_tags, &src_filters).unwrap();
    assert_eq!(r.rung, Rung::Rich);
    assert_eq!(r.dropped_tags, [] as [std::string::String; 0]);
    assert_eq!(
        r.dropped_filters,
        [] as [id_core::presentation_asset::FilterRef; 0]
    );

    let s = plan.resolve(Rung::Static, &src_tags, &src_filters).unwrap();
    assert_eq!(s.rung, Rung::Static);
    assert_eq!(s.art, RenderedArt::Asset("hero-static@1".parse().unwrap()));
    assert_eq!(s.dropped_filters, src_filters);

    let t = plan
        .resolve(Rung::Tileset, &src_tags, &src_filters)
        .unwrap();
    assert_eq!(t.rung, Rung::Tileset);
    assert_eq!(t.dropped_tags, vec!["cape".to_owned()]);
}
