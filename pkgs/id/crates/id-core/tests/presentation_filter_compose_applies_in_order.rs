//! Integration oracle verifying that `FilterRegistry::compose` preserves
//! chain order when all filters match target and client capabilities.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_core::presentation_asset::FilterRef;
use id_core::presentation_filter::{
    AppliesTo, Authority, Capability, ClientCaps, Composition, CostInputs, FilterDef,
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
fn compose_returns_applied_defs_in_exact_chain_order() {
    let mut reg = FilterRegistry::new();
    reg.register(whole_def("a@1", &[Capability::Raster], Rung::Static))
        .expect("reg a");
    reg.register(whole_def(
        "b@1",
        &[Capability::MinTier(Tier::Tier2)],
        Rung::Tileset,
    ))
    .expect("reg b");

    let client = ClientCaps {
        tier: Tier::Tier1,
        has: std::iter::once(Capability::Raster).collect(),
    };
    let chain = [fref("b@1"), fref("a@1")];
    match reg.compose(&chain, Target::Whole, &client) {
        Composition::Applies(defs) => {
            let refs: Vec<FilterRef> = defs.iter().map(|d| d.reference.clone()).collect();
            assert_eq!(refs, chain);
        }
        other => unreachable!("expected Applies, got {other:?}"),
    }
}
