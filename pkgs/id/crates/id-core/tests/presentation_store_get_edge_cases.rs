#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::presentation_asset::{AssetId, AssetRef, AssetStore};

#[test]
fn asset_store_get_and_latest_handle_empty_zero_and_out_of_range_revisions() {
    let mut store = AssetStore::default();
    let hero = AssetId::new("hero").unwrap();
    let ghost = AssetId::new("ghost").unwrap();

    assert!(store.latest(&hero).is_none());

    let v1 = store.publish(hero.clone(), []).unwrap();
    assert_eq!(v1.revision, 1);

    let rev0 = AssetRef {
        id: hero.clone(),
        revision: 0,
    };
    let rev2 = AssetRef {
        id: hero.clone(),
        revision: 2,
    };
    let unknown = AssetRef {
        id: ghost.clone(),
        revision: 1,
    };

    assert!(store.get(&rev0).is_none());
    assert!(store.get(&rev2).is_none());
    assert!(store.get(&unknown).is_none());
    assert!(store.latest(&ghost).is_none());
    assert!(store.get(&v1).is_some());
}
