#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeSet;

use id_core::presentation_asset::FilterRef;
use id_core::presentation_filter::{
    AppliesTo, Authority, ClientCaps, Composition, CostInputs, FilterDef, FilterRegistry, Target,
    Tier,
};
use id_core::presentation_policy::Rung;

fn fref(s: &str) -> FilterRef {
    s.parse().unwrap()
}

#[test]
fn compose_enforces_tier_max_chain_limits() {
    let mut reg = FilterRegistry::new();
    reg.register(FilterDef {
        reference: fref("tint@1"),
        applies_to: AppliesTo::Whole,
        capabilities: BTreeSet::new(),
        cost: CostInputs::default(),
        fallback: Rung::Static,
        authority: Authority::ClientBuiltIn,
        disguise: false,
    })
    .unwrap();

    let tier3 = ClientCaps {
        tier: Tier::Tier3,
        has: BTreeSet::new(),
    };
    assert_eq!(
        reg.compose(&[], Target::Whole, &tier3),
        Composition::Applies(Vec::new())
    );
    assert_eq!(
        reg.compose(&[fref("tint@1")], Target::Whole, &tier3),
        Composition::TooLong { len: 1, max: 0 }
    );

    let tier2 = ClientCaps {
        tier: Tier::Tier2,
        has: BTreeSet::new(),
    };
    let five = vec![fref("tint@1"); 5];
    assert_eq!(
        reg.compose(&five, Target::Whole, &tier2),
        Composition::TooLong { len: 5, max: 4 }
    );
}
