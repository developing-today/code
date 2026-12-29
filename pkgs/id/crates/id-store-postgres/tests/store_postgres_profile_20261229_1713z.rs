//! Capability profile, conservative guarantee, and trait-contract tests for
//! [`id_store_postgres`].

use id_core::port::{
    CapabilityId, PORT_CONTRACT_VERSION, Port, PortKind, PortLimits, RecordStorePort,
};
use id_store_postgres::{PostgresProfile, TXN_MULTI_RECORD, TXN_WHOLE_DATABASE};

fn assert_record_store_port<T: RecordStorePort>(_: &T) {}

#[test]
fn postgres_profile_declares_conservative_guarantees_and_optional_capabilities() {
    let profile = PostgresProfile::new("pg-primary-us-central", "tenant:alpha");
    assert_record_store_port(&profile);

    let desc = profile.descriptor();
    assert_eq!(desc.kind, PortKind::RecordStore);
    assert_eq!(desc.contract_version, PORT_CONTRACT_VERSION);
    assert_eq!(desc.resource_id, "pg-primary-us-central");
    assert_eq!(desc.scope, "tenant:alpha");
    assert!(desc.required_capabilities.is_empty());
    assert_eq!(
        desc.optional_capabilities,
        vec![CapabilityId::SCAN, TXN_MULTI_RECORD, TXN_WHOLE_DATABASE]
    );

    // Conservative durability contract: atomic commits are guaranteed, but
    // durability is never claimed unconditionally independent of server config.
    assert!(!desc.guarantees.durable);
    assert!(desc.guarantees.atomic_commit);
    assert_eq!(desc.limits, PortLimits::default());
}

#[test]
fn postgres_profile_constants_equality_and_debug_are_stable() {
    assert_eq!(TXN_MULTI_RECORD.0, "store.txn.multi-record");
    assert_eq!(TXN_WHOLE_DATABASE.0, "store.txn.whole-database");

    let a = PostgresProfile::new("pg-a", "scope-1");
    let b = a.clone();
    let c = PostgresProfile::new("pg-b", "scope-1");

    assert_eq!(a, b);
    assert_ne!(a, c);
    let debug_text = format!("{a:?}");
    assert!(debug_text.contains("pg-a"));
    assert!(debug_text.contains("scope-1"));
}
