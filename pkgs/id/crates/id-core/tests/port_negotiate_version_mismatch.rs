#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::port::{
    CapabilityId, OperationRequest, PORT_CONTRACT_VERSION, PortDescriptor, PortError, PortKind,
    PortLimits, SemanticGuarantees, negotiate,
};

fn base_descriptor() -> PortDescriptor {
    PortDescriptor {
        kind: PortKind::EventLog,
        contract_version: PORT_CONTRACT_VERSION,
        resource_id: "log-0".to_owned(),
        scope: "tenant-v".to_owned(),
        required_capabilities: vec![CapabilityId::ORDERED_STREAM],
        optional_capabilities: vec![],
        guarantees: SemanticGuarantees::default(),
        limits: PortLimits::default(),
    }
}

#[test]
fn negotiate_refuses_lower_higher_and_zero_protocol_versions() {
    let desc = base_descriptor();
    for bad_ver in [0, PORT_CONTRACT_VERSION - 1, PORT_CONTRACT_VERSION + 1, 99] {
        let req = OperationRequest {
            required_capabilities: vec![CapabilityId::ORDERED_STREAM],
            protocol_version: bad_ver,
        };
        assert_eq!(
            negotiate(&desc, &req),
            Err(PortError::VersionMismatch {
                declared: PORT_CONTRACT_VERSION,
                requested: bad_ver,
            })
        );
    }
}

#[test]
fn version_mismatch_takes_precedence_over_unsupported_capability() {
    let desc = base_descriptor();
    let req = OperationRequest {
        required_capabilities: vec![CapabilityId::RANGE_READ],
        protocol_version: PORT_CONTRACT_VERSION + 1,
    };
    assert_eq!(
        negotiate(&desc, &req),
        Err(PortError::VersionMismatch {
            declared: PORT_CONTRACT_VERSION,
            requested: PORT_CONTRACT_VERSION + 1,
        })
    );
}
