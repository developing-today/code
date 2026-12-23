#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    missing_docs
)]

use id_core::port::{
    CapabilityId, OperationRequest, PORT_CONTRACT_VERSION, PortDescriptor, PortError, PortKind,
    PortLimits, SemanticGuarantees, negotiate,
};

#[test]
fn port_negotiate_grants_advertised_capabilities_and_rejects_mismatches() {
    let desc = PortDescriptor {
        kind: PortKind::MessageStream,
        contract_version: PORT_CONTRACT_VERSION,
        resource_id: "nats-local".to_owned(),
        scope: "default".to_owned(),
        required_capabilities: vec![CapabilityId::ORDERED_STREAM],
        optional_capabilities: vec![CapabilityId::IDEMPOTENT_APPEND],
        guarantees: SemanticGuarantees::default(),
        limits: PortLimits::default(),
    };

    assert!(desc.advertises(CapabilityId::ORDERED_STREAM));
    assert!(desc.advertises(CapabilityId::IDEMPOTENT_APPEND));
    assert!(!desc.advertises(CapabilityId::RANGE_READ));

    let ok_req = OperationRequest {
        required_capabilities: vec![
            CapabilityId::ORDERED_STREAM,
            CapabilityId::IDEMPOTENT_APPEND,
        ],
        protocol_version: PORT_CONTRACT_VERSION,
    };
    let profile = negotiate(&desc, &ok_req).expect("negotiate succeeds");
    assert!(profile.grants(CapabilityId::ORDERED_STREAM));
    assert!(profile.grants(CapabilityId::IDEMPOTENT_APPEND));
    assert!(!profile.grants(CapabilityId::SCAN));

    let bad_ver = OperationRequest {
        required_capabilities: vec![CapabilityId::ORDERED_STREAM],
        protocol_version: PORT_CONTRACT_VERSION + 1,
    };
    assert_eq!(
        negotiate(&desc, &bad_ver),
        Err(PortError::VersionMismatch {
            declared: PORT_CONTRACT_VERSION,
            requested: PORT_CONTRACT_VERSION + 1,
        })
    );

    let unsupported = OperationRequest {
        required_capabilities: vec![CapabilityId::RANGE_READ],
        protocol_version: PORT_CONTRACT_VERSION,
    };
    assert_eq!(
        negotiate(&desc, &unsupported),
        Err(PortError::UnsupportedCapability {
            capability: CapabilityId::RANGE_READ,
            port: PortKind::MessageStream,
        })
    );
}
