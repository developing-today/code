//! Integration tests for `id_config::planes` authorization vs transport carrier composition.
//!
//! Refs #9111, #9141, #10194.

use id_config::{
    ConfigDocument, Denial, LinkKind, PeerClass, PeerOperation, Plane, class_allows,
};

#[test]
fn planes_and_class_ceilings_match_contract_tables() {
    assert_eq!(Plane::ALL.len(), 7);
    for plane in Plane::ALL {
        assert_eq!(Plane::of_section(plane.section()), Some(plane));
    }
    assert_eq!(Plane::of_section("ceilings"), None);
    assert_eq!(Plane::of_section("gates"), None);

    assert!(!class_allows(PeerClass::Unknown, PeerOperation::QueryOut));
    assert!(!class_allows(PeerClass::SendOnly, PeerOperation::SyncAccept));
    assert!(class_allows(PeerClass::SendOnly, PeerOperation::SyncSend));
    assert!(!class_allows(PeerClass::AcceptSignedFrom, PeerOperation::SyncSend));
    assert!(class_allows(PeerClass::AcceptSignedFrom, PeerOperation::SyncAccept));
    assert!(class_allows(PeerClass::FullyTrusted, PeerOperation::Relay));
}

#[test]
fn decide_separates_peer_authorization_from_link_carrier_and_enforces_validity_window() {
    let raw = r#"{
        "schema_version": 1,
        "config_id": "planes-test",
        "revision": 1,
        "mode": "federated-relay",
        "protocol_versions": ["id/2"],
        "ceilings": {"max_hops": 4, "max_bytes": 4096, "max_time_ms": 5000, "max_fan_out": 4},
        "links": {
            "query": {"enabled": true},
            "sync": {"enabled": false},
            "send_only": {"enabled": true}
        },
        "peers": [
            {
                "peer_id": "peer-window",
                "class": "fully_trusted",
                "operations": ["query.out", "sync.send", "sync.accept"],
                "valid_from": "2026-01-01T00:00:00Z",
                "expires_at": "2026-01-02T00:00:00Z"
            }
        ]
    }"#;

    let res = ConfigDocument::parse(raw).and_then(|d| d.resolve());
    assert!(res.is_ok());
    let Ok(resolved) = res else {
        return;
    };

    // Control link is always enabled.
    assert!(LinkKind::Control.enabled_in(&resolved.links));
    assert!(LinkKind::Query.enabled_in(&resolved.links));
    assert!(!LinkKind::Sync.enabled_in(&resolved.links));
    assert!(LinkKind::SendOnly.enabled_in(&resolved.links));

    // 2026-01-01T00:00:00Z = 1767225600, 2026-01-02T00:00:00Z = 1767312000.
    let start_ts: i64 = 1_767_225_600;
    let end_ts: i64 = 1_767_312_000;

    // Before valid_from -> NotYetValid (temporal denial).
    let before = resolved.decide("peer-window", PeerOperation::QueryOut, start_ts - 1);
    assert!(!before.allowed());
    assert!(!before.is_authorized());
    assert_eq!(before.denial(), Some(Denial::NotYetValid));
    assert!(Denial::NotYetValid.is_temporal());

    // At valid_from (inclusive) with enabled Query link -> allowed.
    let active_q = resolved.decide("peer-window", PeerOperation::QueryOut, start_ts);
    assert!(active_q.allowed());
    assert!(active_q.is_authorized());
    assert_eq!(active_q.carrier, Some(LinkKind::Query));

    // SyncSend falls back to SendOnly link when Sync link is disabled.
    let active_send = resolved.decide("peer-window", PeerOperation::SyncSend, start_ts + 60);
    assert!(active_send.allowed());
    assert_eq!(active_send.carrier, Some(LinkKind::SendOnly));

    // SyncAccept is authorized by peer plane, but transport-blocked because Sync link is off.
    let blocked_accept = resolved.decide("peer-window", PeerOperation::SyncAccept, start_ts + 60);
    assert!(!blocked_accept.allowed());
    assert!(blocked_accept.is_authorized());
    assert!(!blocked_accept.has_carrier());
    assert!(blocked_accept.is_transport_blocked());

    // Relay without relay_granted -> RelayNotGranted.
    let relay = resolved.decide("peer-window", PeerOperation::Relay, start_ts + 60);
    assert_eq!(relay.denial(), Some(Denial::RelayNotGranted));

    // At expires_at (exclusive) -> Expired.
    let expired = resolved.decide("peer-window", PeerOperation::QueryOut, end_ts);
    assert_eq!(expired.denial(), Some(Denial::Expired));
    assert!(Denial::Expired.is_temporal());

    // Unknown peer -> UnknownPeer.
    let unknown = resolved.decide("ghost-peer", PeerOperation::QueryOut, start_ts + 60);
    assert_eq!(unknown.denial(), Some(Denial::UnknownPeer));
    assert!(Denial::UnknownPeer.is_unknown());
}
