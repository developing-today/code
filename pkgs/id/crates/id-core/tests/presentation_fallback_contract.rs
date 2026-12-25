#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, missing_docs)]

use id_core::presentation_asset::{AssetId, AssetRef};
use id_core::presentation_fallback::{FallbackCandidate, FallbackError, FallbackPlan, RenderedArt};
use id_core::presentation_policy::Rung;
use std::collections::BTreeSet;

#[test]
fn fallback_candidate_rejects_blank_or_question_mark_glyph() {
    assert!(matches!(
        FallbackCandidate::glyph(" ", BTreeSet::new(), Vec::new()),
        Err(FallbackError::BlankOrUnknownGlyph(_))
    ));
    assert!(matches!(
        FallbackCandidate::glyph("?", BTreeSet::new(), Vec::new()),
        Err(FallbackError::BlankOrUnknownGlyph(_))
    ));
}

#[test]
fn fallback_plan_resolves_richest_allowed_rung_and_tracks_dropped_tags() {
    let source_tags: BTreeSet<String> = ["animated".to_owned(), "solid".to_owned()]
        .into_iter()
        .collect();
    let glyph_tags: BTreeSet<String> = std::iter::once("solid".to_owned()).collect();

    let rich_ref = AssetRef {
        id: AssetId::new("banner").expect("asset id"),
        revision: 1,
    };

    let plan = FallbackPlan {
        rich: Some(FallbackCandidate::asset(
            rich_ref.clone(),
            source_tags.clone(),
            Vec::new(),
        )),
        static_substitute: None,
        tileset: None,
        glyph: FallbackCandidate::glyph("#", glyph_tags, Vec::new()).expect("valid glyph"),
    };

    let rich_res = plan
        .resolve(Rung::Rich, &source_tags, &[])
        .expect("resolve rich");
    assert_eq!(rich_res.rung, Rung::Rich);
    assert_eq!(rich_res.art, RenderedArt::Asset(rich_ref));
    assert_eq!(rich_res.dropped_tags, [] as [std::string::String; 0]);

    let glyph_res = plan
        .resolve(Rung::Static, &source_tags, &[])
        .expect("step down to glyph");
    assert_eq!(glyph_res.rung, Rung::Glyph);
    assert_eq!(glyph_res.dropped_tags, vec!["animated".to_owned()]);
}
