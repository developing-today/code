//! Integration oracle verifying that `PresentationRef::resolve` returns
//! `Resolution::Rich` with whole and declared-part chains in order.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeMap;

use id_core::presentation_asset::{
    AssetId, AssetStore, FilterRef, PartName, PresentationRef, Resolution,
};

#[test]
fn resolve_returns_rich_with_whole_and_part_filter_chains() {
    let mut store = AssetStore::new();
    let cape = PartName::new("cape").expect("part");
    let rev = store
        .publish(AssetId::new("hero").expect("id"), [cape.clone()])
        .expect("publish");

    let tint: FilterRef = "tint@1".parse().expect("filter");
    let sparkle: FilterRef = "fx/sparkle@1".parse().expect("filter");
    let mut parts = BTreeMap::new();
    parts.insert(cape.clone(), vec![sparkle.clone()]);
    let pref = PresentationRef {
        asset: rev.clone(),
        filters: vec![tint.clone()],
        parts,
    };

    match pref.resolve(&store) {
        Resolution::Rich(resolved) => {
            assert_eq!(resolved.revision.reference(), &rev);
            assert_eq!(resolved.whole, &[tint]);
            assert_eq!(resolved.parts, vec![(&cape, &[sparkle][..])]);
        }
        other => unreachable!("expected Rich, got {other:?}"),
    }
}
