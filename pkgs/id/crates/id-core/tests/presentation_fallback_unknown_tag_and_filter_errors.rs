#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeSet;

use id_core::presentation_asset::FilterRef;
use id_core::presentation_fallback::{FallbackCandidate, FallbackError, FallbackPlan};
use id_core::presentation_policy::Rung;

fn f(s: &str) -> FilterRef {
    s.parse().unwrap()
}

#[test]
fn candidate_claiming_unlisted_tag_fails_with_adds_unknown_tag() {
    let source_tags: BTreeSet<String> = std::iter::once("sys.color.red".to_owned()).collect();
    let extra_tags: BTreeSet<String> = ["sys.color.red".to_owned(), "sys.extra".to_owned()]
        .into_iter()
        .collect();
    let plan = FallbackPlan {
        rich: Some(FallbackCandidate::asset(
            "r@1".parse().unwrap(),
            extra_tags,
            vec![],
        )),
        static_substitute: None,
        tileset: None,
        glyph: FallbackCandidate::glyph("G", BTreeSet::new(), vec![]).unwrap(),
    };
    assert_eq!(
        plan.resolve(Rung::Rich, &source_tags, &[]).unwrap_err(),
        FallbackError::AddsUnknownTag("sys.extra".to_owned())
    );
}

#[test]
fn candidate_claiming_absent_or_excess_filter_fails_with_adds_unknown_filter() {
    let source = vec![f("tint@1")];
    let plan_absent = FallbackPlan {
        rich: Some(FallbackCandidate::asset(
            "r@1".parse().unwrap(),
            BTreeSet::new(),
            vec![f("blur@1")],
        )),
        static_substitute: None,
        tileset: None,
        glyph: FallbackCandidate::glyph("G", BTreeSet::new(), vec![]).unwrap(),
    };
    assert_eq!(
        plan_absent
            .resolve(Rung::Rich, &BTreeSet::new(), &source)
            .unwrap_err(),
        FallbackError::AddsUnknownFilter(f("blur@1"))
    );

    let plan_excess = FallbackPlan {
        rich: Some(FallbackCandidate::asset(
            "r@1".parse().unwrap(),
            BTreeSet::new(),
            vec![f("tint@1"), f("tint@1")],
        )),
        static_substitute: None,
        tileset: None,
        glyph: FallbackCandidate::glyph("G", BTreeSet::new(), vec![]).unwrap(),
    };
    assert_eq!(
        plan_excess
            .resolve(Rung::Rich, &BTreeSet::new(), &source)
            .unwrap_err(),
        FallbackError::AddsUnknownFilter(f("tint@1"))
    );
}
