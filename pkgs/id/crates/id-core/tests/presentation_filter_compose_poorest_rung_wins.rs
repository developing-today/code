//! Integration oracle verifying that when multiple filters in a chain fail,
//! `Composition::Falls` selects the poorest authored rung and preserves order.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeSet;

use id_core::presentation_asset::FilterRef;
use id_core::presentation_filter::{
    AppliesTo, Authority, Capability, ClientCaps, Composition, CostInputs, FilterDef, FilterIssue,
    FilterRegistry, Target, Tier,
};
use id_core::presentation_policy::Rung;

fn fref(s: &str) -> FilterRef {
    s.parse().expect("valid filter ref")
}

fn whole_def(name: &str, caps: &[Capability], fallback: Rung) -> FilterDef {
    FilterDef {
        reference: fref(name),
        applies_to: AppliesTo::Whole,
        capabilities: caps.iter().cloned().collect(),
        cost: CostInputs {
            target_area: 64,
            channels: 4,
            passes: 1,
        },
        fallback,
        authority: Authority::ClientBuiltIn,
        disguise: false,
    }
}

#[test]
fn poorest_fallback_rung_wins_across_multiple_failing_filters() {
    let mut reg = FilterRegistry::new();
    reg.register(whole_def("f1@1", &[Capability::Animation], Rung::Static))
        .expect("reg f1");
    reg.register(whole_def("f2@1", &[Capability::GpuFragment], Rung::Glyph))
        .expect("reg f2");

    let client = ClientCaps {
        tier: Tier::Tier1,
        has: BTreeSet::new(),
    };
    assert_eq!(
        reg.compose(&[fref("f1@1"), fref("f2@1")], Target::Whole, &client),
        Composition::Falls {
            to: Rung::Glyph,
            issues: vec![
                FilterIssue::Missing(fref("f1@1"), vec![Capability::Animation]),
                FilterIssue::Missing(fref("f2@1"), vec![Capability::GpuFragment]),
            ],
        }
    );
}
