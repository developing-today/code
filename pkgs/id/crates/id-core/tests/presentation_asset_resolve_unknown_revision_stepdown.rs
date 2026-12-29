//! Integration oracle verifying that resolving an unpublished revision returns
//! `Resolution::StepDown(StepDown::UnknownRevision(_))`.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeMap;

use id_core::presentation_asset::{
    AssetId, AssetRef, AssetStore, PresentationRef, Resolution, StepDown,
};

#[test]
fn unknown_revision_steps_down_without_substituting_another() {
    let mut store = AssetStore::new();
    store
        .publish(AssetId::new("hero").expect("id"), std::iter::empty())
        .expect("publish rev 1");

    let rev2: AssetRef = "hero@2".parse().expect("ref");
    let pref = PresentationRef {
        asset: rev2.clone(),
        filters: Vec::new(),
        parts: BTreeMap::new(),
    };
    assert_eq!(
        pref.resolve(&store),
        Resolution::StepDown(StepDown::UnknownRevision(rev2))
    );
}
