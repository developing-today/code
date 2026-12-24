#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_import_notion::databases::{
    DatabaseConversion, SchemaClaim, SchemaClaimRecord, convert_database,
};
use id_import_notion::{Inventory, Manifest, NOTION_API_VERSION};
use serde_json::json;

#[test]
fn convert_database_fails_for_unknown_database_id() {
    let mut manifest = Manifest::new(
        "ws-db".to_owned(),
        vec!["api".to_owned()],
        NOTION_API_VERSION.to_owned(),
        Inventory::default(),
    )
    .unwrap();
    let res = convert_database(&mut manifest, "db-missing");
    assert!(res.is_err());
}

#[test]
fn schema_claim_and_record_roundtrip_json() {
    let claim = SchemaClaim {
        data_source_id: "ds-1".to_owned(),
        property_id: "prop-1".to_owned(),
        property_name: "Status".to_owned(),
        property_type: "select".to_owned(),
        definition: json!({"type": "select"}),
    };
    let rec = SchemaClaimRecord {
        database_id: "db-1".to_owned(),
        database_note_id: "note-db-1".to_owned(),
        claim: claim.clone(),
        superseded: false,
    };
    let encoded = serde_json::to_string(&rec).unwrap();
    let decoded: SchemaClaimRecord = serde_json::from_str(&encoded).unwrap();
    assert_eq!(decoded, rec);

    let conv = DatabaseConversion {
        database_id: "db-1".to_owned(),
        note_id: "note-db-1".to_owned(),
        schema_claims: vec![claim],
    };
    assert_eq!(conv.schema_claims.len(), 1);
}
