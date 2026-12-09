#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeMap;

use id_core::presentation_asset::{
    AssetId, AssetRef, AssetStore, FilterRef, PartName, PresentationRef, Resolution, StepDown,
};

#[test]
fn unknown_revision_step_down_takes_precedence_over_undeclared_parts() {
    let mut store = AssetStore::new();
    let hero = AssetId::new("hero").unwrap();
    store
        .publish(hero, [PartName::new("cape").unwrap()])
        .unwrap();

    let missing: AssetRef = "hero@2".parse().unwrap();
    let pref = PresentationRef {
        asset: missing.clone(),
        filters: vec![],
        parts: BTreeMap::from([(
            PartName::new("wings").unwrap(),
            vec!["fx/glow@1".parse::<FilterRef>().unwrap()],
        )]),
    };

    assert_eq!(
        pref.resolve(&store),
        Resolution::StepDown(StepDown::UnknownRevision(missing))
    );
}

#[test]
fn undeclared_parts_step_down_lists_all_missing_parts_in_lexical_order() {
    let mut store = AssetStore::new();
    let v1 = store
        .publish(
            AssetId::new("hero").unwrap(),
            [PartName::new("cape").unwrap()],
        )
        .unwrap();

    let pref = PresentationRef {
        asset: v1,
        filters: vec!["tint@1".parse().unwrap()],
        parts: BTreeMap::from([
            (PartName::new("wings").unwrap(), vec![]),
            (
                PartName::new("cape").unwrap(),
                vec!["tint@1".parse().unwrap()],
            ),
            (
                PartName::new("aura").unwrap(),
                vec!["fx/glow@1".parse().unwrap()],
            ),
        ]),
    };

    assert_eq!(
        pref.resolve(&store),
        Resolution::StepDown(StepDown::UndeclaredParts(vec![
            PartName::new("aura").unwrap(),
            PartName::new("wings").unwrap(),
        ]))
    );
}
