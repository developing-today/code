#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Integration tests for `id_config::planes` (Refs #10192).

use id_config::peers::{PeerClass, PeerOperation};
use id_config::planes::{Denial, LinkKind, Plane, authorize, carrier, class_allows};
use id_config::{ConfigDocument, ResolvedLinks};

#[test]
fn plane_sections_roundtrip_and_control_link_is_always_enabled() {
    for plane in Plane::ALL {
        assert_eq!(Plane::of_section(plane.section()), Some(plane));
    }
    assert_eq!(Plane::of_section("nonexistent"), None);

    let default_links = ResolvedLinks::default();
    assert!(LinkKind::Control.enabled_in(&default_links));
    assert!(!LinkKind::Sync.enabled_in(&default_links));
    assert!(!LinkKind::Query.enabled_in(&default_links));
    assert!(!LinkKind::SendOnly.enabled_in(&default_links));
    assert_eq!(carrier(&default_links, PeerOperation::SyncSend), None);
}

#[test]
fn class_allows_enforces_directionality_and_unknown_deny_all() {
    assert!(!class_allows(PeerClass::Unknown, PeerOperation::SyncSend));
    assert!(!class_allows(
        PeerClass::SendOnly,
        PeerOperation::SyncAccept
    ));
    assert!(class_allows(PeerClass::SendOnly, PeerOperation::SyncSend));
    assert!(class_allows(
        PeerClass::AcceptSignedFrom,
        PeerOperation::SyncAccept
    ));
    assert!(!class_allows(
        PeerClass::AcceptSignedFrom,
        PeerOperation::Relay
    ));
    assert!(class_allows(PeerClass::FullyTrusted, PeerOperation::Relay));
}

#[test]
fn decide_requires_both_peer_authorization_and_enabled_carrier() {
    let raw = r#"{
        "schema_version": 1,
        "config_id": "planes-decide",
        "revision": 1,
        "mode": "federated-relay",
        "protocol_versions": ["id/1"],
        "ceilings": {"max_hops": 5, "max_bytes": 4096, "max_time_ms": 5000, "max_fan_out": 8},
        "links": {"query": {"enabled": true}},
        "peers": [
            {
                "peer_id": "trusted-1",
                "class": "fully_trusted",
                "operations": ["query.out", "sync.send"],
                "policy_version": 1
            }
        ]
    }"#;
    let resolved = ConfigDocument::parse(raw)
        .expect("parses")
        .resolve()
        .expect("resolves");

    let query_decision = resolved.decide("trusted-1", PeerOperation::QueryOut, 1_700_000_000);
    assert!(query_decision.allowed());
    assert_eq!(query_decision.carrier, Some(LinkKind::Query));

    let sync_decision = resolved.decide("trusted-1", PeerOperation::SyncSend, 1_700_000_000);
    assert!(sync_decision.authorization.is_ok());
    assert_eq!(sync_decision.carrier, None);
    assert!(!sync_decision.allowed());

    assert_eq!(
        authorize(
            &resolved.peers,
            "ghost",
            PeerOperation::QueryOut,
            1_700_000_000
        ),
        Err(Denial::UnknownPeer)
    );
}
