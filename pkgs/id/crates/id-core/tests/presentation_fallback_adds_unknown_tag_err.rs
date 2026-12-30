//! Integration oracle verifying that a candidate claiming a retained tag
//! not present in `source_tags` fails with `FallbackError::AddsUnknownTag`.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeSet;

use id_core::presentation_fallback::{FallbackCandidate, FallbackError, FallbackPlan};
use id_core::presentation_policy::Rung;

#[test]
fn candidate_cannot_invent_tag_absent_from_source() {
    let extra: BTreeSet<String> = std::iter::once(String::from("sys.invented")).collect();
    let plan = FallbackPlan {
        rich: None,
        static_substitute: None,
        tileset: None,
        glyph: FallbackCandidate::glyph("X", extra, Vec::new()).expect("glyph"),
    };
    assert_eq!(
        plan.resolve(Rung::Glyph, &BTreeSet::new(), &[]),
        Err(FallbackError::AddsUnknownTag(String::from("sys.invented")))
    );
}
