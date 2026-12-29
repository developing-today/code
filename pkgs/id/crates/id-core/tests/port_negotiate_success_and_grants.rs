#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::port::{
    CapabilityId, OperationRequest, PORT_CONTRACT_VERSION, PortDescriptor, PortKind, PortLimits,
    SemanticGuarantees, negotiate,
};

fn sample_descriptor() -> PortDescriptor {
    PortDescriptor {
        kind: PortKind::MessageStream,
        contract_version: PORT_CONTRACT_VERSION,
        resource_id: "stream-1".to_owned(),
        scope: "tenant-a".to_owned(),
        required_capabilities: vec![CapabilityId::ORDERED_STREAM],
        optional_capabilities: vec![
            CapabilityId::IDEMPOTENT_APPEND,
            CapabilityId::SIGNED_RECEIPTS,
        ],
        guarantees: SemanticGuarantees {
            ordered: true,
            durable: true,
            ..SemanticGuarantees::default()
        },
        limits: PortLimits::default(),
    }
}

#[test]
fn negotiate_grants_only_requested_capabilities_in_request_order() {
    let desc = sample_descriptor();
    let req = OperationRequest {
        required_capabilities: vec![
            CapabilityId::IDEMPOTENT_APPEND,
            CapabilityId::ORDERED_STREAM,
        ],
        protocol_version: PORT_CONTRACT_VERSION,
    };

    let profile = negotiate(&desc, &req).unwrap();
    assert_eq!(profile.kind, PortKind::MessageStream);
    assert_eq!(profile.contract_version, PORT_CONTRACT_VERSION);
    assert_eq!(
        profile.granted,
        vec![
            CapabilityId::IDEMPOTENT_APPEND,
            CapabilityId::ORDERED_STREAM,
        ]
    );
    assert!(profile.grants(CapabilityId::IDEMPOTENT_APPEND));
    assert!(profile.grants(CapabilityId::ORDERED_STREAM));
    assert!(!profile.grants(CapabilityId::SIGNED_RECEIPTS));
}

#[test]
fn negotiate_with_empty_requirements_succeeds_with_empty_grants() {
    let desc = sample_descriptor();
    let req = OperationRequest {
        required_capabilities: vec![],
        protocol_version: PORT_CONTRACT_VERSION,
    };

    let profile = negotiate(&desc, &req).unwrap();
    assert_eq!(profile.granted, [] as [id_core::port::CapabilityId; 0]);
    assert!(!profile.grants(CapabilityId::ORDERED_STREAM));
}
