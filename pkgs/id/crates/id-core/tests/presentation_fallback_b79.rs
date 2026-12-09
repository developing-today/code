#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeSet;

use id_core::presentation_asset::{AssetRef, FilterRef};
use id_core::presentation_fallback::{
    FallbackCandidate, FallbackError, FallbackPlan, RenderedArt,
};
use id_core::presentation_policy::Rung;

#[test]
fn resolves_nearest_available_rung_and_records_dropped_items() {
    let static_ref: AssetRef = "tree-static@1".parse().unwrap();
    let f1: FilterRef = "wind@1".parse().unwrap();
    let tags: BTreeSet<String> = ["solid".to_owned(), "animated".to_owned()]
        .into_iter()
        .collect();

    let plan = FallbackPlan {
        rich: None,
        static_substitute: Some(FallbackCandidate::asset(
            static_ref.clone(),
            BTreeSet::from(["solid".to_owned()]),
            vec![],
        )),
        tileset: None,
        glyph: FallbackCandidate::glyph("T", BTreeSet::from(["solid".to_owned()]), vec![]).unwrap(),
    };

    let resolved = plan.resolve(Rung::Rich, &tags, &[f1.clone()]).unwrap();
    assert_eq!(resolved.rung, Rung::Static);
    assert_eq!(resolved.art, RenderedArt::Asset(static_ref));
    assert_eq!(resolved.dropped_tags, vec!["animated".to_owned()]);
    assert_eq!(resolved.dropped_filters, vec![f1]);
}

#[test]
fn rejects_candidate_that_invents_unknown_tag() {
    let plan = FallbackPlan {
        rich: None,
        static_substitute: None,
        tileset: None,
        glyph: FallbackCandidate::glyph("?", BTreeSet::from(["invented".to_owned()]), vec![])
            .unwrap(),
    };
    let err = plan
        .resolve(Rung::Glyph, &BTreeSet::new(), &[])
        .unwrap_err();
    assert_eq!(err, FallbackError::AddsUnknownTag("invented".to_owned()));
}
