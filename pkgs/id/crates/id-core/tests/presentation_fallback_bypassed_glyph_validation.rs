#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeSet;

use id_core::presentation_fallback::{FallbackCandidate, FallbackError, FallbackPlan, RenderedArt};
use id_core::presentation_policy::{Glyph, Rung};

#[test]
fn struct_literal_blank_or_question_glyph_is_rejected_during_resolve() {
    for bad in ["?", " ", "   "] {
        let plan = FallbackPlan {
            rich: None,
            static_substitute: None,
            tileset: None,
            glyph: FallbackCandidate {
                art: RenderedArt::Glyph(Glyph::new(bad).unwrap()),
                retained_tags: BTreeSet::new(),
                retained_filters: vec![],
            },
        };
        assert_eq!(
            plan.resolve(Rung::Rich, &BTreeSet::new(), &[]).unwrap_err(),
            FallbackError::BlankOrUnknownGlyph(bad.to_owned())
        );
    }
}
