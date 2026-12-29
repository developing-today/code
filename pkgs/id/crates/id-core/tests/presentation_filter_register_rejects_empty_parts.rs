//! Integration oracle verifying that a part-scoped filter naming zero parts
//! is refused with `RegistryError::NoParts`.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeSet;

use id_core::presentation_asset::FilterRef;
use id_core::presentation_filter::{
    AppliesTo, Authority, CostInputs, FilterDef, FilterRegistry, RegistryError,
};
use id_core::presentation_policy::Rung;

#[test]
fn part_scoped_filter_with_no_parts_is_rejected() {
    let mut reg = FilterRegistry::new();
    let r: FilterRef = "cape-only@1".parse().expect("filter ref");
    let def = FilterDef {
        reference: r.clone(),
        applies_to: AppliesTo::Parts(BTreeSet::new()),
        capabilities: BTreeSet::new(),
        cost: CostInputs::default(),
        fallback: Rung::Tileset,
        authority: Authority::AssetAuthor,
        disguise: false,
    };
    assert_eq!(reg.register(def), Err(RegistryError::NoParts(r)));
}
