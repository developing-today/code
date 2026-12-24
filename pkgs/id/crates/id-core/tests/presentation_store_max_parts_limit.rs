#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::presentation_asset::{AssetId, AssetRefError, AssetStore, MAX_PARTS, PartName};

#[test]
fn publish_allows_exact_max_parts_and_deduplicates_before_limit_check() {
    let mut store = AssetStore::new();
    let hero = AssetId::new("hero").unwrap();

    // 64 distinct parts repeated twice -> 64 unique parts, must succeed.
    let parts = (0..MAX_PARTS)
        .chain(0..MAX_PARTS)
        .map(|i| PartName::new(&format!("p{i}")).unwrap());
    let v1 = store.publish(hero.clone(), parts).unwrap();
    assert_eq!(v1.revision, 1);
    assert_eq!(store.get(&v1).unwrap().parts().len(), MAX_PARTS);
}

#[test]
fn publish_rejects_over_max_parts_without_advancing_revision_counter() {
    let mut store = AssetStore::new();
    let hero = AssetId::new("hero").unwrap();
    let v1 = store
        .publish(hero.clone(), [PartName::new("cape").unwrap()])
        .unwrap();
    assert_eq!(v1.revision, 1);

    let too_many = (0..=MAX_PARTS).map(|i| PartName::new(&format!("p{i}")).unwrap());
    assert_eq!(
        store.publish(hero.clone(), too_many),
        Err(AssetRefError::TooManyParts(MAX_PARTS + 1))
    );

    // Next valid publish still receives revision 2.
    let v2 = store.publish(hero, []).unwrap();
    assert_eq!(v2.revision, 2);
}
