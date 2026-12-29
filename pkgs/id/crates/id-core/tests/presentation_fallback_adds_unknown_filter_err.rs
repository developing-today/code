//! Integration oracle verifying that a candidate claiming a filter occurrence
//! absent from `source_filters` fails with `FallbackError::AddsUnknownFilter`.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeSet;

use id_core::presentation_asset::FilterRef;
use id_core::presentation_fallback::{FallbackCandidate, FallbackError, FallbackPlan};
use id_core::presentation_policy::Rung;

#[test]
fn candidate_cannot_invent_extra_filter_occurrence() {
    let f: FilterRef = "fx/glow@1".parse().expect("filter ref");
    let plan = FallbackPlan {
        rich: None,
        static_substitute: None,
        tileset: None,
        glyph: FallbackCandidate::glyph("X", BTreeSet::new(), vec![f.clone(), f.clone()])
            .expect("glyph"),
    };
    assert_eq!(
        plan.resolve(Rung::Glyph, &BTreeSet::new(), &[f.clone()]),
        Err(FallbackError::AddsUnknownFilter(f))
    );
}
