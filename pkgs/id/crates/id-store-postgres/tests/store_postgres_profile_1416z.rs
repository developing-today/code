//! Integration tests for `PostgresProfile` record-store port contract,
//! capability declarations, and conservative durability guarantees.

use id_core::port::{
    CapabilityId, PORT_CONTRACT_VERSION, Port, PortKind, PortLimits, RecordStorePort,
};
use id_store_postgres::{PostgresProfile, TXN_MULTI_RECORD, TXN_WHOLE_DATABASE};

fn assert_record_store_port<P: RecordStorePort>(port: &P) -> PortKind {
    port.descriptor().kind
}

#[test]
fn descriptor_matches_conservative_postgres_record_store_contract() {
    let profile = PostgresProfile::new("pg-primary-us-central", "tenant:atlas-prod");
    assert_eq!(assert_record_store_port(&profile), PortKind::RecordStore);

    let desc = profile.descriptor();
    assert_eq!(desc.contract_version, PORT_CONTRACT_VERSION);
    assert_eq!(desc.resource_id, "pg-primary-us-central");
    assert_eq!(desc.scope, "tenant:atlas-prod");
    assert!(desc.required_capabilities.is_empty());
    assert_eq!(
        desc.optional_capabilities,
        vec![CapabilityId::SCAN, TXN_MULTI_RECORD, TXN_WHOLE_DATABASE]
    );
    assert!(!desc.guarantees.durable);
    assert!(desc.guarantees.atomic_commit);
    assert_eq!(desc.limits, PortLimits::default());
}

#[test]
fn capability_identifiers_and_tenant_profile_isolation_are_stable() {
    assert_eq!(TXN_MULTI_RECORD.0, "store.txn.multi-record");
    assert_eq!(TXN_WHOLE_DATABASE.0, "store.txn.whole-database");

    let alpha = PostgresProfile::new("pg-alpha", "tenant:alpha");
    let beta = PostgresProfile::new("pg-beta", "tenant:beta");

    assert_ne!(alpha, beta);
    assert_eq!(
        alpha.descriptor().optional_capabilities,
        beta.descriptor().optional_capabilities
    );
    assert_eq!(alpha.descriptor().guarantees, beta.descriptor().guarantees);
    assert_eq!(alpha.descriptor().limits, beta.descriptor().limits);
}
