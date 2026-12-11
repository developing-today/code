#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::port::{
    BlobStorePort, CapabilityId, EventLogPort, ObjectBucketPort, OperationRequest,
    PORT_CONTRACT_VERSION, Port, PortDescriptor, PortError, PortKind, PortLimits, RecordStorePort,
    RequestTransportPort, SemanticGuarantees, WorldStorePort,
};

struct StubPort {
    desc: PortDescriptor,
}

impl StubPort {
    fn new(kind: PortKind, caps: Vec<CapabilityId>) -> Self {
        Self {
            desc: PortDescriptor {
                kind,
                contract_version: PORT_CONTRACT_VERSION,
                resource_id: "stub".to_owned(),
                scope: "test".to_owned(),
                required_capabilities: caps,
                optional_capabilities: vec![],
                guarantees: SemanticGuarantees::default(),
                limits: PortLimits::default(),
            },
        }
    }
}

impl Port for StubPort {
    fn descriptor(&self) -> &PortDescriptor {
        &self.desc
    }
}

impl RecordStorePort for StubPort {}
impl BlobStorePort for StubPort {}
impl EventLogPort for StubPort {}
impl WorldStorePort for StubPort {}
impl ObjectBucketPort for StubPort {}
impl RequestTransportPort for StubPort {}

fn assert_marker_traits<
    T: RecordStorePort
        + BlobStorePort
        + EventLogPort
        + WorldStorePort
        + ObjectBucketPort
        + RequestTransportPort,
>(
    port: &T,
) {
    assert_eq!(port.descriptor().contract_version, PORT_CONTRACT_VERSION);
}

#[test]
fn port_trait_default_negotiate_delegates_to_descriptor() {
    let port = StubPort::new(PortKind::BlobStore, vec![CapabilityId::RANGE_READ]);
    assert_marker_traits(&port);

    let ok_req = OperationRequest {
        required_capabilities: vec![CapabilityId::RANGE_READ],
        protocol_version: PORT_CONTRACT_VERSION,
    };
    let profile = port.negotiate(&ok_req).unwrap();
    assert!(profile.grants(CapabilityId::RANGE_READ));

    let bad_req = OperationRequest {
        required_capabilities: vec![CapabilityId::SCAN],
        protocol_version: PORT_CONTRACT_VERSION,
    };
    assert_eq!(
        port.negotiate(&bad_req),
        Err(PortError::UnsupportedCapability {
            capability: CapabilityId::SCAN,
            port: PortKind::BlobStore,
        })
    );
}
