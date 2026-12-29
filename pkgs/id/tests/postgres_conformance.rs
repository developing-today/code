#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

//! Oracle: #10175's V4 profile must use the existing record-store port contract,
//! advertise only declared capabilities, and remain behind an explicit feature.

use id_core::port::{
    CapabilityId, OperationRequest, PORT_CONTRACT_VERSION, Port, PortKind, RecordStorePort,
    negotiate,
};
use id_store_postgres::{PostgresProfile, TXN_MULTI_RECORD, TXN_WHOLE_DATABASE};

#[test]
fn postgres_profile_negotiates_only_its_declared_record_store_capabilities() {
    let profile = PostgresProfile::new("cluster/id-primary", "cluster/id-app");
    let descriptor = profile.descriptor();

    assert_eq!(descriptor.kind, PortKind::RecordStore);
    assert_eq!(descriptor.contract_version, PORT_CONTRACT_VERSION);
    assert_eq!(descriptor.resource_id, "cluster/id-primary");
    assert_eq!(descriptor.scope, "cluster/id-app");
    assert!(!descriptor.guarantees.durable);
    assert!(descriptor.guarantees.atomic_commit);
    assert!(!descriptor.guarantees.atomic_outbox);
    assert!(!descriptor.guarantees.exactly_once);

    let requested = OperationRequest {
        required_capabilities: vec![CapabilityId::SCAN, TXN_MULTI_RECORD],
        protocol_version: PORT_CONTRACT_VERSION,
    };
    let negotiated = profile.negotiate(&requested).unwrap();
    assert_eq!(negotiated.granted, requested.required_capabilities);
    assert!(!negotiated.grants(TXN_WHOLE_DATABASE));

    let unsupported = profile.negotiate(&OperationRequest {
        required_capabilities: vec![CapabilityId::ORDERED_STREAM],
        protocol_version: PORT_CONTRACT_VERSION,
    });
    assert!(unsupported.is_err());
}

#[test]
fn postgres_profile_implements_only_the_record_store_port_kind() {
    fn assert_record_store_port<T: RecordStorePort>() {}

    assert_record_store_port::<PostgresProfile>();
}
