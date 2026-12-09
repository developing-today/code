#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeSet;

use id_core::presentation_fallback::{FallbackCandidate, FallbackError, FallbackPlan};
use id_core::presentation_policy::Rung;

#[test]
fn candidate_claiming_unlisted_source_tag_fails_with_adds_unknown_tag() {
    let plan = FallbackPlan {
        rich: None,
        static_substitute: Some(FallbackCandidate::asset(
            "hero-static@1".parse().unwrap(),
            BTreeSet::from(["known".to_owned(), "invented".to_owned()]),
            Vec::new(),
        )),
        tileset: None,
        glyph: FallbackCandidate::glyph("H", BTreeSet::new(), Vec::new()).unwrap(),
    };
    let source_tags = BTreeSet::from(["known".to_owned()]);
    assert_eq!(
        plan.resolve(Rung::Rich, &source_tags, &[]),
        Err(FallbackError::AddsUnknownTag("invented".to_owned()))
    );
}
