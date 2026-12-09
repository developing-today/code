#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::port::{
    CapabilityId, OperationRequest, PORT_CONTRACT_VERSION, PortDescriptor, PortError, PortKind,
    PortLimits, SemanticGuarantees, negotiate,
};

#[test]
fn negotiate_reports_first_missing_capability_and_exact_port_kind() {
    let all_kinds = [
        PortKind::RecordStore,
        PortKind::BlobStore,
        PortKind::EventLog,
        PortKind::WorldStore,
        PortKind::ObjectBucket,
        PortKind::MessageStream,
        PortKind::RequestTransport,
    ];

    for kind in all_kinds {
        let desc = PortDescriptor {
            kind,
            contract_version: PORT_CONTRACT_VERSION,
            resource_id: "res".to_owned(),
            scope: "scope".to_owned(),
            required_capabilities: vec![CapabilityId::SCAN],
            optional_capabilities: vec![],
            guarantees: SemanticGuarantees::default(),
            limits: PortLimits::default(),
        };
        let req = OperationRequest {
            required_capabilities: vec![
                CapabilityId::SCAN,
                CapabilityId::RANGE_READ,
                CapabilityId::ATOMIC_OUTBOX,
            ],
            protocol_version: PORT_CONTRACT_VERSION,
        };
        assert_eq!(
            negotiate(&desc, &req),
            Err(PortError::UnsupportedCapability {
                capability: CapabilityId::RANGE_READ,
                port: kind,
            })
        );
    }
}
