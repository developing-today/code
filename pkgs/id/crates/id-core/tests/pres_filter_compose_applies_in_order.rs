#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeSet;

use id_core::presentation_asset::{FilterRef, PartName};
use id_core::presentation_filter::{
    AppliesTo, Authority, Capability, ClientCaps, Composition, CostInputs, FilterDef,
    FilterRegistry, Target, Tier,
};
use id_core::presentation_policy::Rung;

fn fref(s: &str) -> FilterRef {
    s.parse().unwrap()
}

#[test]
fn compose_applies_part_chain_in_declared_order() {
    let cape = PartName::new("cape").unwrap();
    let mut reg = FilterRegistry::new();
    for (name, cap) in [
        ("wave@1", Capability::Animation),
        ("shine@1", Capability::Raster),
    ] {
        reg.register(FilterDef {
            reference: fref(name),
            applies_to: AppliesTo::Parts(BTreeSet::from([cape.clone()])),
            capabilities: BTreeSet::from([cap]),
            cost: CostInputs::default(),
            fallback: Rung::Static,
            authority: Authority::AssetAuthor,
            disguise: false,
        })
        .unwrap();
    }

    let client = ClientCaps {
        tier: Tier::Tier2,
        has: BTreeSet::from([Capability::Animation, Capability::Raster]),
    };
    let Composition::Applies(defs) = reg.compose(
        &[fref("shine@1"), fref("wave@1")],
        Target::Part(&cape),
        &client,
    ) else {
        panic!("expected Applies");
    };
    let names: Vec<String> = defs.iter().map(|d| d.reference.to_string()).collect();
    assert_eq!(names, vec!["shine@1", "wave@1"]);
}
