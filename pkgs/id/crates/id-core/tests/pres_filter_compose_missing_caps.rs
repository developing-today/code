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
fn min_tier_and_named_capabilities_checked_accurately() {
    let mut reg = FilterRegistry::new();
    reg.register(FilterDef {
        reference: fref("fx/blend@1"),
        applies_to: AppliesTo::Whole,
        capabilities: BTreeSet::from([
            Capability::Raster,
            Capability::BlendMode("screen".to_owned()),
            Capability::MinTier(Tier::Tier1),
        ]),
        cost: CostInputs::default(),
        fallback: Rung::Static,
        authority: Authority::ClientBuiltIn,
        disguise: false,
    })
    .unwrap();

    let tier2 = ClientCaps {
        tier: Tier::Tier2,
        has: BTreeSet::from([Capability::Raster]),
    };
    assert_eq!(
        reg.compose(&[fref("fx/blend@1")], Target::Whole, &tier2),
        Composition::Falls {
            to: Rung::Static,
            issues: vec![FilterIssue::Missing(
                fref("fx/blend@1"),
                vec![
                    Capability::BlendMode("screen".to_owned()),
                    Capability::MinTier(Tier::Tier1),
                ],
            )],
        }
    );
}
