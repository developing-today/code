//! Contract regression tests for the opt-in Postgres record-store capability
//! profile in `id-store-postgres` (#10175).

use id_core::port::{
    CapabilityId, PORT_CONTRACT_VERSION, Port, PortKind, PortLimits, RecordStorePort,
};
use id_store_postgres::{PostgresProfile, TXN_MULTI_RECORD, TXN_WHOLE_DATABASE};

fn assert_record_store_port<P: RecordStorePort>(port: &P) -> PortKind {
    port.descriptor().kind
}

#[test]
fn postgres_profile_declares_stable_port_contract_and_capabilities() {
    let profile = PostgresProfile::new("pg-primary-us-east", "tenant:alpha/records");
    assert_eq!(assert_record_store_port(&profile), PortKind::RecordStore);

    let desc = profile.descriptor();
    assert_eq!(desc.kind, PortKind::RecordStore);
    assert_eq!(desc.contract_version, PORT_CONTRACT_VERSION);
    assert_eq!(desc.resource_id, "pg-primary-us-east");
    assert_eq!(desc.scope, "tenant:alpha/records");
    assert!(desc.required_capabilities.is_empty());
    assert_eq!(
        desc.optional_capabilities,
        vec![CapabilityId::SCAN, TXN_MULTI_RECORD, TXN_WHOLE_DATABASE]
    );
    assert_eq!(desc.limits, PortLimits::default());
}

#[test]
fn postgres_profile_keeps_conservative_durability_and_atomic_commit_guarantees() {
    let profile = PostgresProfile::new("pg-replica-01", "scope:readonly");
    let guarantees = &profile.descriptor().guarantees;

    // Durability depends on server synchronous_commit and storage configuration,
    // so the profile must never assert unconditional durability.
    assert!(!guarantees.durable);
    assert!(guarantees.atomic_commit);
}

#[test]
fn postgres_profile_capability_ids_and_equality_semantics() {
    assert_eq!(TXN_MULTI_RECORD, CapabilityId("store.txn.multi-record"));
    assert_eq!(TXN_WHOLE_DATABASE, CapabilityId("store.txn.whole-database"));

    let p1 = PostgresProfile::new("pg-a", "scope-1");
    let p2 = p1.clone();
    let p3 = PostgresProfile::new("pg-b", "scope-1");
    let p4 = PostgresProfile::new("pg-a", "scope-2");

    assert_eq!(p1, p2);
    assert_ne!(p1, p3);
    assert_ne!(p1, p4);
}
