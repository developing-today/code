#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::HashSet;

use id_core::port::{DataClassification, OperationEnvelope, PORT_CONTRACT_VERSION, PortKind};

#[test]
fn port_kind_has_seven_distinct_hashable_variants() {
    let set: HashSet<PortKind> = [
        PortKind::RecordStore,
        PortKind::BlobStore,
        PortKind::EventLog,
        PortKind::WorldStore,
        PortKind::ObjectBucket,
        PortKind::MessageStream,
        PortKind::RequestTransport,
    ]
    .into_iter()
    .collect();
    assert_eq!(set.len(), 7);
}

#[test]
fn operation_envelope_preserves_identity_scope_deadline_and_classification() {
    assert_ne!(DataClassification::Public, DataClassification::Internal);
    assert_ne!(
        DataClassification::Internal,
        DataClassification::Confidential
    );

    let env = OperationEnvelope {
        operation_id: "op-42".to_owned(),
        idempotency_key: Some("idem-42".to_owned()),
        tenant_scope: "tenant-1".to_owned(),
        authorization_scope: "role:writer".to_owned(),
        deadline_unix_ms: Some(1_700_000_000_000),
        trace_id: "trace-abc".to_owned(),
        protocol_version: PORT_CONTRACT_VERSION,
        data_classification: DataClassification::Confidential,
    };

    let cloned = env.clone();
    assert_eq!(env, cloned);
    assert_eq!(env.idempotency_key.as_deref(), Some("idem-42"));
    assert_eq!(env.data_classification, DataClassification::Confidential);
}
