#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeSet;

use id_core::presentation_asset::FilterRef;
use id_core::presentation_fallback::{FallbackCandidate, FallbackError, FallbackPlan};
use id_core::presentation_policy::Rung;

fn fref(s: &str) -> FilterRef {
    s.parse().unwrap()
}

#[test]
fn absent_or_overcounted_retained_filters_return_adds_unknown_filter() {
    let source = vec![fref("tint@1")];

    let absent = FallbackPlan {
        rich: Some(FallbackCandidate::asset(
            "hero@1".parse().unwrap(),
            BTreeSet::new(),
            vec![fref("blur@1")],
        )),
        static_substitute: None,
        tileset: None,
        glyph: FallbackCandidate::glyph("H", BTreeSet::new(), Vec::new()).unwrap(),
    };
    assert_eq!(
        absent.resolve(Rung::Rich, &BTreeSet::new(), &source),
        Err(FallbackError::AddsUnknownFilter(fref("blur@1")))
    );

    let overcounted = FallbackPlan {
        rich: Some(FallbackCandidate::asset(
            "hero@1".parse().unwrap(),
            BTreeSet::new(),
            vec![fref("tint@1"), fref("tint@1")],
        )),
        static_substitute: None,
        tileset: None,
        glyph: FallbackCandidate::glyph("H", BTreeSet::new(), Vec::new()).unwrap(),
    };
    assert_eq!(
        overcounted.resolve(Rung::Rich, &BTreeSet::new(), &source),
        Err(FallbackError::AddsUnknownFilter(fref("tint@1")))
    );
}
