#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeMap;

use id_config::links::{Links, QueryLink, SendOnlyLink, SyncLink};
use id_config::planes::{Denial, LinkKind, Plane, authorize, carrier, class_allows};
use id_config::{PeerClass, PeerEntry, PeerOperation};

fn make_peer(
    peer_id: &str,
    class: PeerClass,
    operations: Vec<PeerOperation>,
    relay_granted: bool,
) -> PeerEntry {
    PeerEntry {
        peer_id: peer_id.to_owned(),
        class,
        operations,
        relay_granted,
        scope: None,
        policy_version: 1,
        valid_from: None,
        expires_at: None,
        timeout_ms: None,
        priority: None,
        overrides: BTreeMap::new(),
    }
}

#[test]
fn plane_sections_and_class_allows_matrix() {
    for plane in Plane::ALL {
        assert_eq!(Plane::of_section(plane.section()), Some(plane));
    }
    assert_eq!(Plane::of_section("ceilings"), None);

    assert!(class_allows(
        PeerClass::FullyTrusted,
        PeerOperation::SyncAccept
    ));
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
        PeerOperation::SyncSend
    ));
    assert!(!class_allows(PeerClass::Unknown, PeerOperation::QueryOut));
}

#[test]
fn authorize_returns_specific_denial_variants() {
    let peers = vec![
        make_peer(
            "trusted",
            PeerClass::FullyTrusted,
            vec![PeerOperation::SyncSend, PeerOperation::Relay],
            false,
        ),
        make_peer("unknown-cls", PeerClass::Unknown, vec![], false),
    ];

    assert_eq!(
        authorize(&peers, "missing", PeerOperation::SyncSend, 100),
        Err(Denial::UnknownPeer)
    );
    assert_eq!(
        authorize(&peers, "unknown-cls", PeerOperation::SyncSend, 100),
        Err(Denial::UnknownClass)
    );
    assert_eq!(
        authorize(&peers, "trusted", PeerOperation::Relay, 100),
        Err(Denial::RelayNotGranted)
    );
    assert_eq!(
        authorize(&peers, "trusted", PeerOperation::QueryOut, 100),
        Err(Denial::NotConfigured)
    );
    assert_eq!(
        authorize(&peers, "trusted", PeerOperation::SyncSend, 100),
        Ok(())
    );
}

#[test]
fn carrier_prefers_sync_then_send_only_and_control_is_always_enabled() {
    let send_only_links = Links {
        sync: Some(SyncLink {
            enabled: Some(false),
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

    assert!(LinkKind::Control.enabled_in(&send_only_links));
    assert_eq!(
        carrier(&send_only_links, PeerOperation::SyncSend),
        Some(LinkKind::SendOnly)
    );
    assert_eq!(carrier(&send_only_links, PeerOperation::SyncAccept), None);
    assert_eq!(
        carrier(&send_only_links, PeerOperation::QueryOut),
        Some(LinkKind::Query)
    );
}
