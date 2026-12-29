//! Integration oracle verifying that targeting undeclared parts steps down
//! with `StepDown::UndeclaredParts` listing every undeclared part sorted.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeMap;

use id_core::presentation_asset::{
    AssetId, AssetStore, PartName, PresentationRef, Resolution, StepDown,
};

#[test]
fn undeclared_parts_are_reported_in_deterministic_sorted_order() {
    let mut store = AssetStore::new();
    let cape = PartName::new("cape").expect("cape");
    let rev = store
        .publish(AssetId::new("hero").expect("id"), [cape])
        .expect("publish");

    let z_part = PartName::new("z-belt").expect("z-belt");
    let a_part = PartName::new("a-boots").expect("a-boots");
    let mut parts = BTreeMap::new();
    parts.insert(z_part.clone(), Vec::new());
    parts.insert(a_part.clone(), Vec::new());

    let pref = PresentationRef {
        asset: rev,
        filters: Vec::new(),
        parts,
    };
    assert_eq!(
        pref.resolve(&store),
        Resolution::StepDown(StepDown::UndeclaredParts(vec![a_part, z_part]))
    );
}
