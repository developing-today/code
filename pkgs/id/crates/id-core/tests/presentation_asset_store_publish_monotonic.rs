//! Integration oracle verifying that `AssetStore::publish` assigns revision
//! 1, then 2, preserves revision 1 immutably, and advances `latest`.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_core::presentation_asset::{AssetId, AssetStore, PartName};

#[test]
fn publishing_new_revision_preserves_prior_revisions_immutably() {
    let mut store = AssetStore::new();
    let hero = AssetId::new("hero").expect("id");
    let cape = PartName::new("cape").expect("part");
    let hat = PartName::new("hat").expect("part");

    let r1 = store.publish(hero.clone(), [cape.clone()]).expect("rev 1");
    let r2 = store.publish(hero.clone(), [hat.clone()]).expect("rev 2");

    assert_eq!(r1.revision, 1);
    assert_eq!(r2.revision, 2);
    assert!(store.get(&r1).expect("get r1").declares(&cape));
    assert!(!store.get(&r1).expect("get r1").declares(&hat));
    assert_eq!(store.latest(&hero).expect("latest").reference(), &r2);
}
