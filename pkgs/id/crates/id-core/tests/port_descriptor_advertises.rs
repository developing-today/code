#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::port::{
    CapabilityId, PORT_CONTRACT_VERSION, PortDescriptor, PortKind, PortLimits, SemanticGuarantees,
};

#[test]
fn semantic_guarantees_and_port_limits_default_to_unclaimed() {
    let g = SemanticGuarantees::default();
    assert!(!g.ordered);
    assert!(!g.durable);
    assert!(!g.atomic_commit);
    assert!(!g.atomic_outbox);
    assert!(!g.exactly_once);

    let l = PortLimits::default();
    assert_eq!(l.max_record_bytes, None);
    assert_eq!(l.max_batch_records, None);
    assert_eq!(l.max_message_bytes, None);
}

#[test]
fn port_descriptor_advertises_union_of_required_and_optional_capabilities() {
    let desc = PortDescriptor {
        kind: PortKind::RecordStore,
        contract_version: PORT_CONTRACT_VERSION,
        resource_id: "records-main".to_owned(),
        scope: "tenant-alpha".to_owned(),
        required_capabilities: vec![CapabilityId::SCAN],
        optional_capabilities: vec![CapabilityId::ATOMIC_OUTBOX],
        guarantees: SemanticGuarantees {
            durable: true,
            atomic_commit: true,
            ..SemanticGuarantees::default()
        },
        limits: PortLimits {
            max_record_bytes: Some(65_536),
            max_batch_records: Some(128),
            max_message_bytes: None,
        },
    };

    assert!(desc.advertises(CapabilityId::SCAN));
    assert!(desc.advertises(CapabilityId::ATOMIC_OUTBOX));
    assert!(!desc.advertises(CapabilityId::ORDERED_STREAM));
    assert!(!desc.advertises(CapabilityId::SIGNED_RECEIPTS));
}
