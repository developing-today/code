//! Integration oracle verifying that `AssetStore::publish` accepts exactly
//! `MAX_PARTS` (64) distinct parts and rejects 65 with `TooManyParts(65)`.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_core::presentation_asset::{AssetId, AssetRefError, AssetStore, MAX_PARTS, PartName};

#[test]
fn publish_accepts_max_parts_and_rejects_one_over() {
    assert_eq!(MAX_PARTS, 64);
    let mut store = AssetStore::new();
    let ok_parts: Vec<PartName> = (0..MAX_PARTS)
        .map(|i| PartName::new(&format!("p{i}")).expect("part"))
        .collect();
    assert!(
        store
            .publish(AssetId::new("ok").expect("id"), ok_parts)
            .is_ok()
    );

    let too_many: Vec<PartName> = (0..=MAX_PARTS)
        .map(|i| PartName::new(&format!("p{i}")).expect("part"))
        .collect();
    assert_eq!(
        store.publish(AssetId::new("over").expect("id"), too_many),
        Err(AssetRefError::TooManyParts(MAX_PARTS + 1))
    );
}
