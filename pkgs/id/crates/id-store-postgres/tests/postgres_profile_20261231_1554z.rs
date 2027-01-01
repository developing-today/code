//! Cloud record-store capability profile contract tests for `id-store-postgres`
//! (Refs #10175).

use id_core::port::{CapabilityId, PORT_CONTRACT_VERSION, Port, PortKind, RecordStorePort};
use id_store_postgres::{PostgresProfile, TXN_MULTI_RECORD, TXN_WHOLE_DATABASE};

fn require_record_store<P: RecordStorePort>(port: &P) -> PortKind {
    port.descriptor().kind
}

#[test]
fn postgres_profile_declares_exact_record_store_capabilities_and_excludes_stream_caps() {
    let profile = PostgresProfile::new("pg-cloud-1554z", "tenant:fleet-cloud");
    assert_eq!(require_record_store(&profile), PortKind::RecordStore);

    let desc = profile.descriptor();
    assert_eq!(desc.kind, PortKind::RecordStore);
    assert_eq!(desc.contract_version, PORT_CONTRACT_VERSION);
    assert_eq!(desc.resource_id, "pg-cloud-1554z");
    assert_eq!(desc.scope, "tenant:fleet-cloud");
    assert!(desc.required_capabilities.is_empty());

    assert_eq!(desc.optional_capabilities.len(), 3);
    assert!(desc.optional_capabilities.contains(&CapabilityId::SCAN));
    assert!(desc.optional_capabilities.contains(&TXN_MULTI_RECORD));
    assert!(desc.optional_capabilities.contains(&TXN_WHOLE_DATABASE));
    assert!(
        !desc
            .optional_capabilities
            .contains(&CapabilityId::ORDERED_STREAM)
    );
    assert!(
        !desc
            .optional_capabilities
            .contains(&CapabilityId::IDEMPOTENT_APPEND)
    );

    assert_eq!(TXN_MULTI_RECORD.0, "store.txn.multi-record");
    assert_eq!(TXN_WHOLE_DATABASE.0, "store.txn.whole-database");
}

#[test]
fn postgres_profile_enforces_conservative_guarantees_default_limits_and_scope_isolation() {
    let prod = PostgresProfile::new("pg-cluster-primary", "scope:prod");
    let staging = PostgresProfile::new("pg-cluster-primary", "scope:staging");
    let other_cluster = PostgresProfile::new("pg-cluster-replica", "scope:prod");

    assert_eq!(prod, prod.clone());
    assert_ne!(prod, staging);
    assert_ne!(prod, other_cluster);

    let g = &prod.descriptor().guarantees;
    assert!(!g.durable);
    assert!(g.atomic_commit);
    assert!(!g.ordered);
    assert!(!g.atomic_outbox);
    assert!(!g.exactly_once);

    let limits = &prod.descriptor().limits;
    assert_eq!(limits.max_record_bytes, None);
    assert_eq!(limits.max_batch_records, None);
    assert_eq!(limits.max_message_bytes, None);
}
