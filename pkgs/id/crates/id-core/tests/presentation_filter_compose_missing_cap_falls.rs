//! Integration oracle verifying that a client lacking `GpuFragment` or
//! `MinTier(Tier1)` falls to the filter's authored rung with `FilterIssue::Missing`.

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
fn missing_capabilities_report_all_unsatisfied_requirements() {
    let mut reg = FilterRegistry::new();
    let need = [Capability::GpuFragment, Capability::MinTier(Tier::Tier1)];
    reg.register(whole_def("gpu@1", &need, Rung::Tileset))
        .expect("register");

    let client_t2 = ClientCaps {
        tier: Tier::Tier2,
        has: BTreeSet::new(),
    };
    assert_eq!(
        reg.compose(&[fref("gpu@1")], Target::Whole, &client_t2),
        Composition::Falls {
            to: Rung::Tileset,
            issues: vec![FilterIssue::Missing(fref("gpu@1"), need.to_vec())],
        }
    );
}
