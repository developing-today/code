#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeSet;

use id_core::port::{CapabilityId, PORT_CONTRACT_VERSION};

#[test]
fn port_contract_version_and_builtin_capability_ids_match_contract() {
    assert_eq!(PORT_CONTRACT_VERSION, 2);

    let pairs = [
        (CapabilityId::ORDERED_STREAM, "stream.ordered"),
        (CapabilityId::IDEMPOTENT_APPEND, "stream.idempotent-append"),
        (CapabilityId::ATOMIC_OUTBOX, "commit.atomic-outbox"),
        (CapabilityId::RANGE_READ, "blob.range-read"),
        (CapabilityId::SCAN, "store.scan"),
        (CapabilityId::SIGNED_RECEIPTS, "transport.signed-receipts"),
    ];

    let mut seen = BTreeSet::new();
    for (cap, expected) in pairs {
        assert_eq!(cap.0, expected);
        assert_eq!(cap.to_string(), expected);
        assert!(seen.insert(cap));
    }
    assert_eq!(seen.len(), 6);
}

#[test]
fn custom_capability_id_supports_equality_ordering_and_display() {
    let custom = CapabilityId("custom.read-only");
    assert_eq!(custom.to_string(), "custom.read-only");
    assert_ne!(custom, CapabilityId::SCAN);
    assert!(CapabilityId::RANGE_READ < CapabilityId::ORDERED_STREAM);
}
