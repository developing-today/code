#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeMap;

use id_core::presentation_asset::{
    AssetId, AssetRef, AssetRefError, AssetStore, FilterRef, PartName, PresentationRef, Resolution,
    StepDown,
};

#[test]
fn asset_store_publishes_revisions_and_resolves_declared_parts() {
    let mut store = AssetStore::new();
    let id = AssetId::new("hero-sprite").unwrap();
    let cape = PartName::new("cape").unwrap();
    let sword = PartName::new("sword").unwrap();

    let rev1 = store.publish(id.clone(), [cape.clone()]).unwrap();
    assert_eq!(rev1.revision, 1);
    assert!(store.get(&rev1).unwrap().declares(&cape));
    assert!(!store.get(&rev1).unwrap().declares(&sword));
    assert_eq!(store.latest(&id).unwrap().reference(), &rev1);

    let glow: FilterRef = "glow@1".parse().unwrap();
    let pref = PresentationRef {
        asset: rev1.clone(),
        filters: vec![glow.clone()],
        parts: BTreeMap::from([(cape.clone(), vec![glow.clone()])]),
    };
    assert!(matches!(pref.resolve(&store), Resolution::Rich(_)));

    let missing_part = PresentationRef {
        asset: rev1,
        filters: vec![],
        parts: BTreeMap::from([(sword, vec![glow])]),
    };
    assert!(matches!(
        missing_part.resolve(&store),
        Resolution::StepDown(StepDown::UndeclaredParts(_))
    ));
}

#[test]
fn rejects_invalid_names_and_unknown_revisions() {
    assert!(matches!(
        AssetId::new(""),
        Err(AssetRefError::InvalidName(_))
    ));
    let store = AssetStore::new();
    let unknown: AssetRef = "missing-asset@9".parse().unwrap();
    let pref = PresentationRef {
        asset: unknown,
        filters: vec![],
        parts: BTreeMap::new(),
    };
    assert!(matches!(
        pref.resolve(&store),
        Resolution::StepDown(StepDown::UnknownRevision(_))
    ));
}
