#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeSet;

use id_core::presentation_asset::FilterRef;
use id_core::presentation_fallback::{FallbackCandidate, FallbackPlan};
use id_core::presentation_policy::Rung;

fn f(s: &str) -> FilterRef {
    s.parse().unwrap()
}

#[test]
fn duplicate_source_filters_subtract_retained_multiset_counts() {
    let source = vec![f("tint@1"), f("blur@1"), f("tint@1"), f("glow@2")];
    let plan = FallbackPlan {
        rich: Some(FallbackCandidate::asset(
            "r@1".parse().unwrap(),
            BTreeSet::new(),
            vec![f("tint@1"), f("glow@2")],
        )),
        static_substitute: Some(FallbackCandidate::asset(
            "s@1".parse().unwrap(),
            BTreeSet::new(),
            vec![],
        )),
        tileset: None,
        glyph: FallbackCandidate::glyph("F", BTreeSet::new(), vec![]).unwrap(),
    };

    // First tint@1 and glow@2 are retained; blur@1 and the second tint@1 are dropped in order.
    let res = plan.resolve(Rung::Rich, &BTreeSet::new(), &source).unwrap();
    assert_eq!(res.dropped_filters, vec![f("blur@1"), f("tint@1")]);

    let res_static = plan
        .resolve(Rung::Static, &BTreeSet::new(), &source)
        .unwrap();
    assert_eq!(res_static.dropped_filters, source);
}
