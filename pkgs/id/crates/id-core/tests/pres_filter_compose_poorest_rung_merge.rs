#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeSet;

use id_core::presentation_asset::FilterRef;
use id_core::presentation_filter::{
    AppliesTo, Authority, Capability, ClientCaps, Composition, CostInputs, FilterDef, FilterIssue,
    FilterRegistry, Target, Tier,
};
use id_core::presentation_policy::Rung;

fn fref(s: &str) -> FilterRef {
    s.parse().unwrap()
}

#[test]
fn multiple_failing_filters_fall_to_poorest_rung() {
    let mut reg = FilterRegistry::new();
    for (name, cap, fb) in [
        ("a@1", Capability::Raster, Rung::Static),
        ("b@1", Capability::Animation, Rung::Glyph),
        ("c@1", Capability::GpuFragment, Rung::Tileset),
    ] {
        reg.register(FilterDef {
            reference: fref(name),
            applies_to: AppliesTo::Whole,
            capabilities: BTreeSet::from([cap]),
            cost: CostInputs::default(),
            fallback: fb,
            authority: Authority::ClientBuiltIn,
            disguise: false,
        })
        .unwrap();
    }

    let empty_client = ClientCaps {
        tier: Tier::Tier1,
        has: BTreeSet::new(),
    };
    assert_eq!(
        reg.compose(
            &[fref("a@1"), fref("b@1"), fref("c@1")],
            Target::Whole,
            &empty_client
        ),
        Composition::Falls {
            to: Rung::Glyph,
            issues: vec![
                FilterIssue::Missing(fref("a@1"), vec![Capability::Raster]),
                FilterIssue::Missing(fref("b@1"), vec![Capability::Animation]),
                FilterIssue::Missing(fref("c@1"), vec![Capability::GpuFragment]),
            ],
        }
    );
}
