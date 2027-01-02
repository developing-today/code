//! Contract tests for `id_config::peers` public types, directionality, and timeout precedence.
//!
//! Refs #9141.

use std::collections::BTreeMap;

use id_config::{OperationOverride, PeerClass, PeerEntry, PeerOperation};

#[test]
fn peer_class_wire_names_and_directionality() {
    assert_eq!(PeerClass::default(), PeerClass::Unknown);
    assert_eq!(PeerClass::Unknown.as_str(), "unknown");
    assert_eq!(PeerClass::FullyTrusted.as_str(), "fully_trusted");
    assert_eq!(PeerClass::SendOnly.as_str(), "send_only");
    assert_eq!(PeerClass::AcceptSignedFrom.as_str(), "accept_signed_from");

    assert!(PeerClass::Unknown.is_unknown());
    assert!(!PeerClass::Unknown.allows_inbound());
    assert!(!PeerClass::Unknown.allows_outbound());

    assert!(!PeerClass::FullyTrusted.is_unknown());
    assert!(PeerClass::FullyTrusted.allows_inbound());
    assert!(PeerClass::FullyTrusted.allows_outbound());

    assert!(!PeerClass::SendOnly.is_unknown());
    assert!(!PeerClass::SendOnly.allows_inbound());
    assert!(PeerClass::SendOnly.allows_outbound());

    assert!(!PeerClass::AcceptSignedFrom.is_unknown());
    assert!(PeerClass::AcceptSignedFrom.allows_inbound());
    assert!(!PeerClass::AcceptSignedFrom.allows_outbound());
}

#[test]
fn peer_operation_wire_names_and_relay_predicate() {
    let cases = [
        (PeerOperation::SyncAccept, "sync.accept", false),
        (PeerOperation::SyncSend, "sync.send", false),
        (PeerOperation::QueryOut, "query.out", false),
        (PeerOperation::QueryAnswer, "query.answer", false),
        (PeerOperation::Relay, "relay", true),
    ];
    for (op, wire, is_relay) in cases {
        assert_eq!(op.as_str(), wire);
        assert_eq!(op.is_relay(), is_relay);
        let parsed: Result<PeerOperation, _> = serde_json::from_str(&format!("\"{wire}\""));
        assert!(parsed.is_ok());
        assert_eq!(parsed.ok(), Some(op));
    }
}

#[test]
fn operation_override_emptiness_and_unknown_field_rejection() {
    assert!(OperationOverride::default().is_empty());

    let with_timeout = OperationOverride {
        adapter: None,
        timeout_ms: Some(1_250),
    };
    assert!(!with_timeout.is_empty());

    let with_adapter = OperationOverride {
        adapter: Some("iroh".to_owned()),
        timeout_ms: None,
    };
    assert!(!with_adapter.is_empty());

    let bad: Result<OperationOverride, _> =
        serde_json::from_str("{\"timeout_ms\": 100, \"class\": \"fully_trusted\"}");
    assert!(bad.is_err());
}

#[test]
fn peer_entry_grants_validity_and_timeout_precedence() {
    let mut overrides = BTreeMap::new();
    overrides.insert(
        PeerOperation::QueryOut,
        OperationOverride {
            adapter: Some("iroh".to_owned()),
            timeout_ms: Some(750),
        },
    );
    overrides.insert(
        PeerOperation::SyncAccept,
        OperationOverride {
            adapter: Some("iroh".to_owned()),
            timeout_ms: None,
        },
    );

    let entry = PeerEntry {
        peer_id: "peer-alpha".to_owned(),
        class: PeerClass::FullyTrusted,
        operations: vec![
            PeerOperation::SyncAccept,
            PeerOperation::SyncSend,
            PeerOperation::QueryOut,
        ],
        relay_granted: false,
        scope: None,
        policy_version: 2,
        valid_from: Some("2027-01-01T00:00:00Z".to_owned()),
        expires_at: None,
        timeout_ms: Some(2_500),
        priority: Some(10),
        overrides,
    };

    assert!(entry.grants(PeerOperation::SyncAccept));
    assert!(entry.grants(PeerOperation::QueryOut));
    assert!(!entry.grants(PeerOperation::Relay));
    assert!(entry.has_validity_window());
    assert_eq!(entry.override_count(), 2);

    // Precedence: per-operation override -> per-peer timeout -> fanout default.
    assert_eq!(
        entry.effective_timeout_ms(PeerOperation::QueryOut, 5_000),
        750
    );
    assert_eq!(
        entry.effective_timeout_ms(PeerOperation::SyncAccept, 5_000),
        2_500
    );
    assert_eq!(
        entry.effective_timeout_ms(PeerOperation::SyncSend, 5_000),
        2_500
    );

    let no_peer_timeout = PeerEntry {
        timeout_ms: None,
        ..entry
    };
    assert_eq!(
        no_peer_timeout.effective_timeout_ms(PeerOperation::SyncSend, 5_000),
        5_000
    );
    assert_eq!(
        no_peer_timeout.effective_timeout_ms(PeerOperation::QueryOut, 5_000),
        750
    );
}
