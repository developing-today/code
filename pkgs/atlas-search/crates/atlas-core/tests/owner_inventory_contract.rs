//! Contract tests for `atlas_core::owner_inventory`.

use atlas_core::owner_inventory::{
    INVENTORY_FORMAT, OwnerInventory, PatternClass, SECRET_REFERENCE_ENV,
};

#[test]
fn owner_inventory_constants_and_pattern_class_serde() {
    assert_eq!(INVENTORY_FORMAT, "atlas-owner-inventory/v1");
    assert_eq!(SECRET_REFERENCE_ENV, "ATLAS_OWNER_INVENTORY_SECRET_NAME");

    for cls in [
        PatternClass::Address,
        PatternClass::Phone,
        PatternClass::FamilyName,
        PatternClass::AccountIdFragment,
    ] {
        let json = serde_json::to_string(&cls).expect("serialize");
        let decoded: PatternClass = serde_json::from_str(&json).expect("deserialize");
        assert_eq!(decoded, cls);
    }

    assert!(OwnerInventory::from_json("not-json").is_err());
    assert!(OwnerInventory::from_json("{}").is_err());
}
