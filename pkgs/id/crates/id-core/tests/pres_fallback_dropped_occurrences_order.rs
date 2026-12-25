#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeSet;

use id_core::presentation_asset::FilterRef;
use id_core::presentation_fallback::{FallbackCandidate, FallbackPlan};
use id_core::presentation_policy::Rung;

fn fref(s: &str) -> FilterRef {
    s.parse().unwrap()
}

#[test]
fn dropped_filters_preserves_source_order_and_remaining_multiplicity() {
    let source = vec![fref("a@1"), fref("b@1"), fref("a@1"), fref("c@1")];
    let plan = FallbackPlan {
        rich: Some(FallbackCandidate::asset(
            "hero@1".parse().unwrap(),
            BTreeSet::new(),
            vec![fref("a@1")],
        )),
        static_substitute: None,
        tileset: None,
        glyph: FallbackCandidate::glyph("H", BTreeSet::new(), Vec::new()).unwrap(),
    };
    let resolved = plan.resolve(Rung::Rich, &BTreeSet::new(), &source).unwrap();
    assert_eq!(
        resolved.dropped_filters,
        vec![fref("b@1"), fref("a@1"), fref("c@1")]
    );
}
