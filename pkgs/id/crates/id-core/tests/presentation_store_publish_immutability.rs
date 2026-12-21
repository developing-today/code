#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeSet;

use id_core::presentation_asset::{AssetId, AssetStore, PartName};

#[test]
fn publish_numbers_revisions_per_asset_and_keeps_prior_revisions_immutable() {
    let mut store = AssetStore::new();
    let hero = AssetId::new("hero").unwrap();
    let mount = AssetId::new("mount").unwrap();
    let cape = PartName::new("cape").unwrap();
    let hood = PartName::new("hood").unwrap();
    let saddle = PartName::new("saddle").unwrap();

    // Duplicate part inputs deduplicate cleanly.
    let h1 = store
        .publish(hero.clone(), [cape.clone(), cape.clone()])
        .unwrap();
    let h2 = store.publish(hero.clone(), [hood.clone()]).unwrap();
    let m1 = store.publish(mount.clone(), [saddle.clone()]).unwrap();

    assert_eq!(h1.revision, 1);
    assert_eq!(h2.revision, 2);
    assert_eq!(m1.revision, 1);

    let rev1 = store.get(&h1).unwrap();
    assert_eq!(rev1.reference(), &h1);
    assert_eq!(rev1.parts(), &BTreeSet::from([cape.clone()]));
    assert!(rev1.declares(&cape));
    assert!(!rev1.declares(&hood));

    let latest_hero = store.latest(&hero).unwrap();
    assert_eq!(latest_hero.reference(), &h2);
    assert!(latest_hero.declares(&hood));
    assert!(!latest_hero.declares(&cape));

    assert_eq!(store.latest(&mount).unwrap().reference(), &m1);
}
