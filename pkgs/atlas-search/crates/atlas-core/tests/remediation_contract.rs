//! Contract tests for `atlas_core::remediation`.

use atlas_core::remediation::{
    is_valid_vector_table_identifier, InventoryReport, MappingStatus, INVENTORY_FORMAT,
};

#[test]
fn remediation_constants_status_and_table_identifier_validation() {
    assert_eq!(INVENTORY_FORMAT, "atlas-remediation-inventory/v3");
    assert!(InventoryReport::absence_holds(0));
    assert!(!InventoryReport::absence_holds(1));

    for status in [
        MappingStatus::Verified,
        MappingStatus::MissingDestination,
        MappingStatus::HashMismatch,
        MappingStatus::MissingVector,
        MappingStatus::VectorMismatch,
    ] {
        assert!(!status.as_str().is_empty());
        let json = serde_json::to_string(&status).expect("serialize");
        let decoded: MappingStatus = serde_json::from_str(&json).expect("deserialize");
        assert_eq!(decoded, status);
    }

    assert!(is_valid_vector_table_identifier("chunk_vectors_v1"));
    assert!(!is_valid_vector_table_identifier("chunks; DROP TABLE x"));
    assert!(!is_valid_vector_table_identifier(""));
}
