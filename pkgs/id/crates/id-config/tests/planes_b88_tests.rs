#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeMap;

use id_config::links::{Links, QueryLink, SendOnlyLink, SyncLink};
use id_config::peers::{PeerClass, PeerEntry, PeerOperation};
use id_config::planes::{Denial, LinkKind, Plane, authorize, carrier, class_allows};

#[test]
fn plane_all_sections_round_trip_cleanly() {
    assert_eq!(Plane::ALL.len(), 7);
    for plane in Plane::ALL {
        let sec = plane.section();
        assert_eq!(Plane::of_section(sec), Some(plane));
    }
    assert_eq!(Plane::of_section("nonexistent"), None);
}

#[test]
fn class_allows_enforces_trust_class_ceilings() {
    assert!(!class_allows(PeerClass::Unknown, PeerOperation::SyncAccept));
    assert!(!class_allows(PeerClass::Unknown, PeerOperation::QueryOut));
    assert!(class_allows(PeerClass::SendOnly, PeerOperation::SyncSend));
    assert!(!class_allows(
        PeerClass::SendOnly,
        PeerOperation::SyncAccept
    ));
    assert!(class_allows(
        PeerClass::AcceptSignedFrom,
        PeerOperation::SyncAccept
    ));
    assert!(class_allows(PeerClass::FullyTrusted, PeerOperation::Relay));
}

#[test]
fn authorize_distinguishes_unknown_not_configured_and_relay_denials() {
    let peer = PeerEntry {
        peer_id: "peer-1".to_owned(),
        class: PeerClass::FullyTrusted,
        operations: vec![PeerOperation::QueryOut],
        relay_granted: false,
        scope: None,
        policy_version: 1,
        valid_from: None,
        expires_at: None,
        timeout_ms: None,
        priority: None,
        overrides: BTreeMap::new(),
    };
    let peers = vec![peer];

    assert_eq!(
        authorize(
            &peers,
            "missing-peer",
            PeerOperation::QueryOut,
            1_700_000_000
        ),
        Err(Denial::UnknownPeer)
    );
    assert_eq!(
        authorize(&peers, "peer-1", PeerOperation::QueryOut, 1_700_000_000),
        Ok(())
    );
    assert_eq!(
        authorize(&peers, "peer-1", PeerOperation::SyncAccept, 1_700_000_000),
        Err(Denial::NotConfigured)
    );
    assert_eq!(
        authorize(&peers, "peer-1", PeerOperation::Relay, 1_700_000_000),
        Err(Denial::RelayNotGranted)
    );
    assert_eq!(Denial::UnknownPeer.as_str(), "unknown_peer");
}

#[test]
fn carrier_selects_enabled_link_kind_and_respects_disabled_links() {
    let disabled = Links::default().resolved();
    assert_eq!(carrier(&disabled, PeerOperation::QueryOut), None);
    assert_eq!(carrier(&disabled, PeerOperation::SyncAccept), None);
    assert!(LinkKind::Control.enabled_in(&disabled));

    let enabled = Links {
        sync: Some(SyncLink {
            enabled: Some(true),
            ..SyncLink::default()
        }),
        query: Some(QueryLink {
            enabled: Some(true),
            timeout_ms: None,
        }),
        send_only: Some(SendOnlyLink {
            enabled: Some(true),
            ..SendOnlyLink::default()
        }),
        control: None,
    }
    .resolved();

    assert_eq!(
        carrier(&enabled, PeerOperation::QueryOut),
        Some(LinkKind::Query)
    );
    assert_eq!(
        carrier(&enabled, PeerOperation::SyncAccept),
        Some(LinkKind::Sync)
    );
    assert_eq!(LinkKind::ALL.len(), 4);
}
