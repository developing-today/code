//! Integration tests for `id-store-postgres` capability profile descriptor,
//! transaction capability constants, and conservative durability guarantees
//! (`Refs #10175`).

use id_core::port::{CapabilityId, PORT_CONTRACT_VERSION, Port, PortKind, RecordStorePort};
use id_store_postgres::{PostgresProfile, TXN_MULTI_RECORD, TXN_WHOLE_DATABASE};

fn assert_record_store_port<P: RecordStorePort>(port: &P) -> &str {
    port.descriptor().resource_id.as_str()
}

#[test]
fn postgres_profile_declares_conservative_guarantees_and_optional_txn_caps() {
    assert_eq!(TXN_MULTI_RECORD, CapabilityId("store.txn.multi-record"));
    assert_eq!(TXN_WHOLE_DATABASE, CapabilityId("store.txn.whole-database"));

    let profile = PostgresProfile::new("fleet-pg-primary", "tenant:cloud-prod");
    assert_eq!(assert_record_store_port(&profile), "fleet-pg-primary");

    let desc = profile.descriptor();
    assert_eq!(desc.kind, PortKind::RecordStore);
    assert_eq!(desc.contract_version, PORT_CONTRACT_VERSION);
    assert_eq!(desc.resource_id, "fleet-pg-primary");
    assert_eq!(desc.scope, "tenant:cloud-prod");
    assert!(desc.required_capabilities.is_empty());
    assert_eq!(
        desc.optional_capabilities,
        vec![CapabilityId::SCAN, TXN_MULTI_RECORD, TXN_WHOLE_DATABASE]
    );

    // Conservative durability: atomic_commit is guaranteed, durable stays false
    // until server synchronous_commit/storage posture is verified.
    assert!(!desc.guarantees.durable);
    assert!(desc.guarantees.atomic_commit);
}

#[test]
fn postgres_profile_equality_distinguishes_resource_and_scope() {
    let a = PostgresProfile::new("pg-a", "scope-1");
    let a_clone = a.clone();
    let b = PostgresProfile::new("pg-b", "scope-1");
    let c = PostgresProfile::new("pg-a", "scope-2");

    assert_eq!(a, a_clone);
    assert_ne!(a, b);
    assert_ne!(a, c);
}
