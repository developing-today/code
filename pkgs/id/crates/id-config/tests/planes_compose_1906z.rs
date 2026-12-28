#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_config::{
    CONFIG_SCHEMA_VERSION, ConfigDocument, Denial, LinkKind, PeerClass, PeerOperation, Plane,
};

fn doc_with_peers_and_links(extra: &str) -> String {
    format!(
        r#"{{
  "schema_version": {CONFIG_SCHEMA_VERSION},
  "config_id": "cfg-planes",
  "revision": 1,
  "mode": "single-node",
  "protocol_versions": ["id/1.0"],
  "ceilings": {{
    "max_hops": 4,
    "max_bytes": 1048576,
    "max_time_ms": 5000,
    "max_fan_out": 4
  }}{extra}
}}"#
    )
}

#[test]
fn plane_sections_and_link_carriers_match_design_contract() {
    assert_eq!(Plane::ALL.len(), 7);
    for plane in Plane::ALL {
        assert_eq!(Plane::of_section(plane.section()), Some(plane));
    }
    assert_eq!(Plane::of_section("ceilings"), None);

    assert_eq!(LinkKind::ALL.len(), 4);
    assert_eq!(LinkKind::Control.as_str(), "control");
    assert_eq!(
        LinkKind::carriers(PeerOperation::SyncAccept),
        &[LinkKind::Sync]
    );
    assert_eq!(
        LinkKind::carriers(PeerOperation::SyncSend),
        &[LinkKind::Sync, LinkKind::SendOnly]
    );
    assert_eq!(
        LinkKind::carriers(PeerOperation::Relay),
        &[LinkKind::Query]
    );

    assert!(!id_config::planes::class_allows(
        PeerClass::Unknown,
        PeerOperation::SyncSend
    ));
    assert!(id_config::planes::class_allows(
        PeerClass::FullyTrusted,
        PeerOperation::SyncSend
    ));
}

#[test]
fn decide_separates_peer_authorization_from_link_carrier_availability() {
    // Peer authorized for sync_send, but all configurable links omitted (off).
    let no_links = r#",
  "peers": [
    {
      "peer_id": "peer-alpha",
      "class": "fully_trusted",
      "operations": ["sync.send"],
      "policy_version": 1
    }
  ]"#;
    let resolved_no_links = ConfigDocument::parse(&doc_with_peers_and_links(no_links))
        .unwrap()
        .resolve()
        .unwrap();

    // Control link is always enabled even when configurable links are off.
    assert!(LinkKind::Control.enabled_in(&resolved_no_links.links));

    let blocked = resolved_no_links.decide("peer-alpha", PeerOperation::SyncSend, 1_700_000_000);
    assert!(blocked.is_authorized());
    assert!(!blocked.has_carrier());
    assert!(blocked.is_transport_blocked());
    assert!(!blocked.allowed());
    assert_eq!(blocked.denial(), None);

    // Unknown peer is denied by authorization.
    let unknown = resolved_no_links.decide("peer-stranger", PeerOperation::SyncSend, 1_700_000_000);
    assert!(!unknown.is_authorized());
    assert_eq!(unknown.denial(), Some(Denial::UnknownPeer));
    assert!(Denial::UnknownPeer.is_unknown());

    // Enabling send_only link allows sync_send without granting unconfigured relay.
    let with_send_only = r#",
  "peers": [
    {
      "peer_id": "peer-alpha",
      "class": "fully_trusted",
      "operations": ["sync.send"],
      "policy_version": 1
    }
  ],
  "links": {
    "send_only": { "enabled": true }
  }"#;
    let resolved_with_link = ConfigDocument::parse(&doc_with_peers_and_links(with_send_only))
        .unwrap()
        .resolve()
        .unwrap();

    let ok = resolved_with_link.decide("peer-alpha", PeerOperation::SyncSend, 1_700_000_000);
    assert!(ok.allowed());
    assert!(ok.is_authorized());
    assert!(ok.has_carrier());
    assert!(!ok.is_transport_blocked());

    let no_relay = resolved_with_link.decide("peer-alpha", PeerOperation::Relay, 1_700_000_000);
    assert!(!no_relay.allowed());
    assert_eq!(no_relay.denial(), Some(Denial::RelayNotGranted));
}
