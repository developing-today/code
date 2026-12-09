#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeMap;

use id_core::presentation_asset::{
    AssetId, AssetStore, FilterRef, PartName, PresentationRef, Resolution,
};

#[test]
fn resolve_pins_named_revision_and_preserves_filter_chain_order() {
    let mut store = AssetStore::new();
    let hero = AssetId::new("hero").unwrap();
    let cape = PartName::new("cape").unwrap();
    let helm = PartName::new("helm").unwrap();

    let v1 = store
        .publish(hero.clone(), [helm.clone(), cape.clone()])
        .unwrap();
    let _v2 = store.publish(hero, []).unwrap();

    let f_tint: FilterRef = "tint@2".parse().unwrap();
    let f_blur: FilterRef = "fx/blur@1".parse().unwrap();
    let f_sparkle: FilterRef = "fx/sparkle@3".parse().unwrap();

    let pref = PresentationRef {
        asset: v1.clone(),
        filters: vec![f_blur.clone(), f_tint.clone()],
        parts: BTreeMap::from([
            (helm.clone(), vec![f_tint.clone()]),
            (cape.clone(), vec![f_sparkle.clone(), f_blur.clone()]),
        ]),
    };

    let Resolution::Rich(resolved) = pref.resolve(&store) else {
        panic!("expected Resolution::Rich");
    };
    assert_eq!(resolved.revision.reference(), &v1);
    assert_eq!(resolved.whole, &[f_blur.clone(), f_tint.clone()]);
    assert_eq!(
        resolved.parts,
        vec![
            (&cape, &[f_sparkle, f_blur][..]),
            (&helm, &[f_tint][..]),
        ]
    );
}
