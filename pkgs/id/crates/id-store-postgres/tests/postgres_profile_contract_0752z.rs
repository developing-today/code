//! Contract and capability-profile regression tests for `id_store_postgres`.
//!
//! Pins the opt-in Postgres record-store port descriptor (`#10175`),
//! transactional capability IDs, and conservative durability guarantees.

use id_core::port::{
    CapabilityId, PORT_CONTRACT_VERSION, Port, PortKind, RecordStorePort,
};
use id_store_postgres::{PostgresProfile, TXN_MULTI_RECORD, TXN_WHOLE_DATABASE};

fn assert_record_store_port<P: RecordStorePort>(port: &P) -> PortKind {
    port.descriptor().kind
}

#[test]
fn postgres_profile_declares_record_store_contract_and_txn_capabilities() {
    let profile = PostgresProfile::new("pg-primary-us-east", "tenant:fleet-alpha");
    assert_eq!(assert_record_store_port(&profile), PortKind::RecordStore);

    let desc = profile.descriptor();
    assert_eq!(desc.kind, PortKind::RecordStore);
    assert_eq!(desc.contract_version, PORT_CONTRACT_VERSION);
    assert_eq!(desc.resource_id, "pg-primary-us-east");
    assert_eq!(desc.scope, "tenant:fleet-alpha");
    assert!(desc.required_capabilities.is_empty());

    assert!(desc.optional_capabilities.contains(&CapabilityId::SCAN));
    assert!(desc.optional_capabilities.contains(&TXN_MULTI_RECORD));
    assert!(desc.optional_capabilities.contains(&TXN_WHOLE_DATABASE));
    assert_eq!(desc.optional_capabilities.len(), 3);
}

#[test]
fn postgres_profile_makes_conservative_durability_claim_and_isolates_scopes() {
    let a = PostgresProfile::new("pg-cluster-a", "scope:prod");
    let b = PostgresProfile::new("pg-cluster-a", "scope:staging");
    let a_clone = a.clone();

    assert_eq!(a, a_clone);
    assert_ne!(a, b);
    assert!(!a.descriptor().guarantees.durable);
    assert!(a.descriptor().guarantees.atomic_commit);
    assert_eq!(TXN_MULTI_RECORD.0, "store.txn.multi-record");
    assert_eq!(TXN_WHOLE_DATABASE.0, "store.txn.whole-database");
}
