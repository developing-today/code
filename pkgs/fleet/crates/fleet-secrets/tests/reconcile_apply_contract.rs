use fleet_secrets::reconcile::apply::{OWNING_STEP, RETIREMENT_FIELD, UPDATE_OPERATION};

#[test]
fn apply_module_constants_match_reconciliation_contract() {
    assert_eq!(OWNING_STEP, 8);
    assert_eq!(UPDATE_OPERATION, "native-update-in-place");
    assert_eq!(RETIREMENT_FIELD, "fleet.lifecycle");
    assert!(!UPDATE_OPERATION.contains("delete"));
    assert!(RETIREMENT_FIELD.starts_with("fleet."));
}
