//! Integration oracle verifying that publishing revision 2 with a new part
//! does not cause a `PresentationRef` pinned to revision 1 to adopt that part.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeMap;

use id_core::presentation_asset::{
    AssetId, AssetStore, PartName, PresentationRef, Resolution, StepDown,
};

#[test]
fn reference_pinned_to_rev1_does_not_inherit_rev2_parts() {
    let mut store = AssetStore::new();
    let hero = AssetId::new("hero").expect("id");
    let wings = PartName::new("wings").expect("part");

    let rev1 = store
        .publish(hero.clone(), std::iter::empty())
        .expect("rev 1");
    let _rev2 = store.publish(hero, [wings.clone()]).expect("rev 2");

    let mut parts = BTreeMap::new();
    parts.insert(wings.clone(), Vec::new());
    let pref = PresentationRef {
        asset: rev1,
        filters: Vec::new(),
        parts,
    };
    assert_eq!(
        pref.resolve(&store),
        Resolution::StepDown(StepDown::UndeclaredParts(vec![wings]))
    );
}
