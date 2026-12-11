use std::collections::BTreeSet;

use fleet_registry::{
    Capability, LAPTOP_AGENT_PYTHON_CLI_CONTRACT, Variant, compatibility_contracts_for,
    connect_capabilities, full_capabilities, serve_capabilities,
};

#[test]
fn capability_ids_are_unique_and_profiles_are_nested() {
    let ids: BTreeSet<&str> = Capability::ALL.iter().map(|c| c.id()).collect();
    assert_eq!(ids.len(), Capability::ALL.len());

    let full = full_capabilities();
    let serve = serve_capabilities();
    let connect = connect_capabilities();

    assert!(connect.is_subset(&full));
    assert!(serve.is_subset(&full));
    assert!(connect.len() <= full.len());
}

#[test]
fn compatibility_contracts_and_variant_names_are_pinned() {
    assert_eq!(
        compatibility_contracts_for(true),
        &[LAPTOP_AGENT_PYTHON_CLI_CONTRACT]
    );
    assert!(compatibility_contracts_for(false).is_empty());

    assert!(!Variant::Full.name().is_empty());
    assert!(!Variant::Serve.name().is_empty());
    assert!(!Variant::Connect.name().is_empty());
    assert_ne!(Variant::Full.name(), Variant::Connect.name());
}
