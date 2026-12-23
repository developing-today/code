#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    missing_docs
)]

use id_core::presentation_asset::{
    AssetId, AssetRef, AssetStore, MAX_NAME_LEN, MAX_PARTS, PartName, PresentationRef, Resolution,
    StepDown,
};
use std::collections::BTreeMap;

#[test]
fn asset_store_publish_and_presentation_ref_resolution() {
    assert_eq!(MAX_NAME_LEN, 64);
    assert_eq!(MAX_PARTS, 64);

    let mut store = AssetStore::new();
    let id = AssetId::new("hero-sprite").expect("valid asset id");
    let body = PartName::new("body").expect("valid part");
    let hat = PartName::new("hat").expect("valid part");

    let rev1 = store
        .publish(id.clone(), [body.clone()])
        .expect("publish rev1");
    assert_eq!(rev1.revision, 1);
    assert!(store.get(&rev1).expect("stored rev1").declares(&body));
    assert_eq!(store.latest(&id).expect("latest").reference(), &rev1);

    let pref_ok = PresentationRef {
        asset: rev1.clone(),
        filters: Vec::new(),
        parts: BTreeMap::from([(body, Vec::new())]),
    };
    assert!(matches!(pref_ok.resolve(&store), Resolution::Rich(_)));

    let pref_missing_part = PresentationRef {
        asset: rev1,
        filters: Vec::new(),
        parts: BTreeMap::from([(hat.clone(), Vec::new())]),
    };
    assert_eq!(
        pref_missing_part.resolve(&store),
        Resolution::StepDown(StepDown::UndeclaredParts(vec![hat]))
    );

    let unknown_ref = AssetRef { id, revision: 99 };
    let pref_unknown = PresentationRef {
        asset: unknown_ref.clone(),
        filters: Vec::new(),
        parts: BTreeMap::new(),
    };
    assert_eq!(
        pref_unknown.resolve(&store),
        Resolution::StepDown(StepDown::UnknownRevision(unknown_ref))
    );
}
