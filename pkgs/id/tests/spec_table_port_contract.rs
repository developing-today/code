//! Spec-derived test table: Port contracts & capability negotiation (issue #20793).
//!
//! Contract source: `pkgs/id/crates/id-core/src/port.rs` (Slice 9110-02, #10160).
//!
//! - `PORT_CONTRACT_VERSION == 2`.
//! - `CapabilityId::family()` returns the prefix before the first `.` (or the
//!   full ID if no dot is present).
//! - `PortKind::as_str()`, `DataClassification::{as_str, is_restricted}`, and
//!   `PortError::code()` have fixed stable machine-readable labels.
//! - `negotiate(descriptor, operation)` checks `protocol_version == contract_version`
//!   first (`PortError::VersionMismatch`), then checks that every required
//!   capability is advertised (required or optional) by the descriptor
//!   (`PortError::UnsupportedCapability`), returning a `NegotiatedProfile`
//!   granting exactly the requested capabilities and no unrequested extras.
//!
//! Coverage statement: covers `PORT_CONTRACT_VERSION`, `CapabilityId` constants
//! and family parsing, exhaustive `PortKind`, `DataClassification`, and
//! `PortError::code()` tables, `PortDescriptor` helpers, and `negotiate`
//! admission/refusal boundaries.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::port::{
    CapabilityId, DataClassification, OperationRequest, PORT_CONTRACT_VERSION, PortDescriptor,
    PortError, PortKind, PortLimits, SemanticGuarantees, negotiate,
};

#[test]
fn port_constants_kinds_classifications_and_error_codes_table() {
    assert_eq!(PORT_CONTRACT_VERSION, 2);

    let cap_rows: &[(CapabilityId, &str, &str)] = &[
        (CapabilityId::ORDERED_STREAM, "stream.ordered", "stream"),
        (
            CapabilityId::IDEMPOTENT_APPEND,
            "stream.idempotent-append",
            "stream",
        ),
        (
            CapabilityId::ATOMIC_OUTBOX,
            "commit.atomic-outbox",
            "commit",
        ),
        (CapabilityId::RANGE_READ, "blob.range-read", "blob"),
        (CapabilityId::SCAN, "store.scan", "store"),
        (
            CapabilityId::SIGNED_RECEIPTS,
            "transport.signed-receipts",
            "transport",
        ),
        (CapabilityId("custom"), "custom", "custom"),
    ];
    for &(cap, exp_str, exp_family) in cap_rows {
        assert_eq!(cap.as_str(), exp_str);
        assert_eq!(cap.to_string(), exp_str);
        assert_eq!(cap.family(), exp_family);
    }

    let kind_rows: &[(PortKind, &str)] = &[
        (PortKind::RecordStore, "record_store"),
        (PortKind::BlobStore, "blob_store"),
        (PortKind::EventLog, "event_log"),
        (PortKind::WorldStore, "world_store"),
        (PortKind::ObjectBucket, "object_bucket"),
        (PortKind::MessageStream, "message_stream"),
        (PortKind::RequestTransport, "request_transport"),
    ];
    for &(kind, exp) in kind_rows {
        assert_eq!(kind.as_str(), exp);
    }

    let class_rows: &[(DataClassification, &str, bool)] = &[
        (DataClassification::Public, "public", false),
        (DataClassification::Internal, "internal", false),
        (DataClassification::Confidential, "confidential", true),
    ];
    for &(cls, exp_str, exp_restricted) in class_rows {
        assert_eq!(cls.as_str(), exp_str);
        assert_eq!(cls.is_restricted(), exp_restricted);
    }

    let err_rows: &[(PortError, &str)] = &[
        (
            PortError::UnsupportedCapability {
                capability: CapabilityId::SCAN,
                port: PortKind::RecordStore,
            },
            "unsupported_capability",
        ),
        (
            PortError::Conditional {
                capability: CapabilityId::RANGE_READ,
                condition: "aligned".to_string(),
            },
            "conditional",
        ),
        (
            PortError::LimitExceeded {
                limit: "max_record_bytes",
                declared: 1024,
                requested: 2048,
            },
            "limit_exceeded",
        ),
        (
            PortError::UnenforceableWritePolicy {
                policy: "quorum".to_string(),
                port: PortKind::WorldStore,
            },
            "unenforceable_write_policy",
        ),
        (
            PortError::VersionMismatch {
                declared: 2,
                requested: 1,
            },
            "version_mismatch",
        ),
    ];
    for (err, exp_code) in err_rows {
        assert_eq!(err.code(), *exp_code);
    }
}

#[test]
fn port_negotiate_table() {
    let descriptor = PortDescriptor {
        kind: PortKind::MessageStream,
        contract_version: PORT_CONTRACT_VERSION,
        resource_id: "stream-0".to_string(),
        scope: "tenant-a".to_string(),
        required_capabilities: vec![CapabilityId::ORDERED_STREAM],
        optional_capabilities: vec![CapabilityId::IDEMPOTENT_APPEND],
        guarantees: SemanticGuarantees {
            ordered: true,
            durable: true,
            atomic_commit: false,
            atomic_outbox: false,
            exactly_once: false,
        },
        limits: PortLimits::default(),
    };

    assert!(descriptor.is_current_contract());
    assert_eq!(descriptor.capability_count(), 2);
    assert!(descriptor.advertises(CapabilityId::ORDERED_STREAM));
    assert!(descriptor.advertises(CapabilityId::IDEMPOTENT_APPEND));
    assert!(!descriptor.advertises(CapabilityId::RANGE_READ));

    // Empty requirement succeeds with empty granted profile.
    let empty_req = OperationRequest {
        required_capabilities: vec![],
        protocol_version: PORT_CONTRACT_VERSION,
    };
    let empty_prof = negotiate(&descriptor, &empty_req).expect("empty req succeeds");
    assert!(empty_prof.is_empty());
    assert_eq!(empty_prof.granted_count(), 0);

    // Requesting one optional capability grants only that capability (no unrequested extras).
    let opt_req = OperationRequest {
        required_capabilities: vec![CapabilityId::IDEMPOTENT_APPEND],
        protocol_version: PORT_CONTRACT_VERSION,
    };
    let opt_prof = negotiate(&descriptor, &opt_req).expect("optional cap succeeds");
    assert_eq!(opt_prof.kind, PortKind::MessageStream);
    assert_eq!(opt_prof.contract_version, PORT_CONTRACT_VERSION);
    assert_eq!(opt_prof.granted_count(), 1);
    assert!(opt_prof.grants(CapabilityId::IDEMPOTENT_APPEND));
    assert!(!opt_prof.grants(CapabilityId::ORDERED_STREAM));

    // Version mismatch fails before capability check.
    let bad_ver = OperationRequest {
        required_capabilities: vec![CapabilityId::RANGE_READ],
        protocol_version: 1,
    };
    assert_eq!(
        negotiate(&descriptor, &bad_ver),
        Err(PortError::VersionMismatch {
            declared: 2,
            requested: 1,
        })
    );

    // Unadvertised capability fails with UnsupportedCapability.
    let missing_cap = OperationRequest {
        required_capabilities: vec![CapabilityId::ORDERED_STREAM, CapabilityId::RANGE_READ],
        protocol_version: PORT_CONTRACT_VERSION,
    };
    assert_eq!(
        negotiate(&descriptor, &missing_cap),
        Err(PortError::UnsupportedCapability {
            capability: CapabilityId::RANGE_READ,
            port: PortKind::MessageStream,
        })
    );
}
