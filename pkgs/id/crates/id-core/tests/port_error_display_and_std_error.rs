#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::error::Error;

use id_core::port::{CapabilityId, PortError, PortKind};

#[test]
fn all_port_error_variants_format_informative_display_messages() {
    let unsupported = PortError::UnsupportedCapability {
        capability: CapabilityId::RANGE_READ,
        port: PortKind::BlobStore,
    };
    let s1 = unsupported.to_string();
    assert!(s1.contains("BlobStore"), "{s1}");
    assert!(s1.contains("blob.range-read"), "{s1}");
    assert!(unsupported.source().is_none());

    let conditional = PortError::Conditional {
        capability: CapabilityId::ATOMIC_OUTBOX,
        condition: "single-partition only".to_owned(),
    };
    let s2 = conditional.to_string();
    assert!(s2.contains("commit.atomic-outbox"), "{s2}");
    assert!(s2.contains("single-partition only"), "{s2}");

    let limit = PortError::LimitExceeded {
        limit: "max_record_bytes",
        declared: 4096,
        requested: 8192,
    };
    let s3 = limit.to_string();
    assert!(s3.contains("max_record_bytes"), "{s3}");
    assert!(s3.contains("4096"), "{s3}");
    assert!(s3.contains("8192"), "{s3}");

    let mismatch = PortError::VersionMismatch {
        declared: 2,
        requested: 1,
    };
    let s4 = mismatch.to_string();
    assert!(s4.contains('2'), "{s4}");
    assert!(s4.contains('1'), "{s4}");
}
