#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_import_notion::rows::{
    ExternalisedReason, NotImportedProperty, PropertyClaim, RelationSide, RelationType,
    RowClaimKind, convert_row,
};
use id_import_notion::{Inventory, Manifest, NOTION_API_VERSION};
use serde_json::json;

#[test]
fn convert_row_fails_for_unknown_page_id() {
    let mut manifest = Manifest::new(
        "ws-rows".to_owned(),
        vec!["api".to_owned()],
        NOTION_API_VERSION.to_owned(),
        Inventory::default(),
    )
    .unwrap();
    assert!(convert_row(&mut manifest, "row-missing").is_err());
}

#[test]
fn property_claim_and_relation_types_roundtrip_json() {
    let claim = PropertyClaim {
        kind: RowClaimKind::Value,
        data_source_id: "ds-1".to_owned(),
        property_id: "prop-title".to_owned(),
        property_name: "Title".to_owned(),
        property_type: "title".to_owned(),
        value: json!({"title": []}),
        definition: None,
    };
    let encoded = serde_json::to_string(&claim).unwrap();
    assert!(!encoded.contains("definition"));
    let decoded: PropertyClaim = serde_json::from_str(&encoded).unwrap();
    assert_eq!(decoded, claim);

    let rel = RelationType::Single {
        side: RelationSide {
            data_source_id: "ds-1".to_owned(),
            property_id: "rel-1".to_owned(),
        },
    };
    assert_eq!(rel, rel.clone());
    assert_ne!(
        ExternalisedReason::OutsideImportSet,
        ExternalisedReason::NotTargetSourceRow
    );

    let skipped = NotImportedProperty {
        data_source_id: "ds-1".to_owned(),
        property_id: "p-btn".to_owned(),
        property_name: "Click".to_owned(),
        property_type: "button".to_owned(),
    };
    assert_eq!(skipped.property_type, "button");
}
