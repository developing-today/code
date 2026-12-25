//! Integration oracle verifying that applying a `Whole` filter to a part or
//! a `Parts` filter to `Target::Whole` yields `FilterIssue::WrongTarget`.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeSet;

use id_core::presentation_asset::{FilterRef, PartName};
use id_core::presentation_filter::{
    AppliesTo, Authority, ClientCaps, Composition, CostInputs, FilterDef, FilterIssue,
    FilterRegistry, Target, Tier,
};
use id_core::presentation_policy::Rung;

#[test]
fn mismatched_target_falls_to_authored_rung_with_wrong_target() {
    let mut reg = FilterRegistry::new();
    let cape = PartName::new("cape").expect("part");
    let part_ref: FilterRef = "cape-fx@1".parse().expect("ref");
    reg.register(FilterDef {
        reference: part_ref.clone(),
        applies_to: AppliesTo::Parts(std::iter::once(cape.clone()).collect()),
        capabilities: BTreeSet::new(),
        cost: CostInputs::default(),
        fallback: Rung::Tileset,
        authority: Authority::World,
        disguise: false,
    })
    .expect("register");

    let client = ClientCaps {
        tier: Tier::Tier1,
        has: BTreeSet::new(),
    };
    assert_eq!(
        reg.compose(&[part_ref.clone()], Target::Whole, &client),
        Composition::Falls {
            to: Rung::Tileset,
            issues: vec![FilterIssue::WrongTarget(part_ref)],
        }
    );
}
