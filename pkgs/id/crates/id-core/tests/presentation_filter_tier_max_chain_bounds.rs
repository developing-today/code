//! Integration oracle verifying `Tier::max_chain` bounds (8/4/0) and that
//! `FilterRegistry::compose` rejects chains exceeding the client tier bound.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeSet;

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
fn tier_max_chain_bounds_reject_overlong_chains() {
    assert_eq!(Tier::Tier1.max_chain(), 8);
    assert_eq!(Tier::Tier2.max_chain(), 4);
    assert_eq!(Tier::Tier3.max_chain(), 0);

    let mut reg = FilterRegistry::new();
    reg.register(whole_def("tint@1", &[], Rung::Static))
        .expect("register");

    let client_t3 = ClientCaps {
        tier: Tier::Tier3,
        has: BTreeSet::new(),
    };
    assert_eq!(
        reg.compose(&[fref("tint@1")], Target::Whole, &client_t3),
        Composition::TooLong { len: 1, max: 0 }
    );

    let client_t2 = ClientCaps {
        tier: Tier::Tier2,
        has: BTreeSet::new(),
    };
    let five = vec![fref("tint@1"); 5];
    assert_eq!(
        reg.compose(&five, Target::Whole, &client_t2),
        Composition::TooLong { len: 5, max: 4 }
    );
}
