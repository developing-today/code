#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeMap;

use id_config::{
    Denial, LinkKind, PeerClass, PeerEntry, PeerOperation, Plane, ResolvedLinks, authorize,
    carrier, class_allows,
};

fn peer(class: PeerClass, operations: Vec<PeerOperation>, relay_granted: bool) -> PeerEntry {
    PeerEntry {
        peer_id: "peer-1".to_owned(),
        class,
        operations,
        relay_granted,
        scope: None,
        policy_version: 1,
        valid_from: Some("2026-01-01T00:00:00Z".to_owned()),
        expires_at: Some("2027-01-01T00:00:00Z".to_owned()),
        timeout_ms: None,
        priority: None,
        overrides: BTreeMap::new(),
    }
}

#[test]
fn plane_section_round_trip_and_unknown_section() {
    for plane in Plane::ALL {
        assert_eq!(Plane::of_section(plane.section()), Some(plane));
    }
    assert_eq!(Plane::of_section("ceilings"), None);
    assert_eq!(Plane::of_section("unknown"), None);
}

#[test]
fn authorize_enforces_time_window_class_and_relay_grant() {
    let entries = vec![peer(
        PeerClass::FullyTrusted,
        vec![PeerOperation::SyncSend, PeerOperation::Relay],
        false,
    )];
    let inside = 1_780_000_000_i64;
    let before = 1_700_000_000_i64;
    let after = 1_850_000_000_i64;

    assert_eq!(
        authorize(&entries, "missing", PeerOperation::SyncSend, inside),
        Err(Denial::UnknownPeer)
    );
    assert_eq!(
        authorize(&entries, "peer-1", PeerOperation::SyncSend, before),
        Err(Denial::NotYetValid)
    );
    assert_eq!(
        authorize(&entries, "peer-1", PeerOperation::SyncSend, after),
        Err(Denial::Expired)
    );
    assert_eq!(
        authorize(&entries, "peer-1", PeerOperation::SyncSend, inside),
        Ok(())
    );
    assert_eq!(
        authorize(&entries, "peer-1", PeerOperation::Relay, inside),
        Err(Denial::RelayNotGranted)
    );
    assert_eq!(
        authorize(&entries, "peer-1", PeerOperation::QueryOut, inside),
        Err(Denial::NotConfigured)
    );
}

#[test]
fn class_allows_and_carrier_selection_match_plane_rules() {
    assert!(!class_allows(
        PeerClass::SendOnly,
        PeerOperation::SyncAccept
    ));
    assert!(class_allows(PeerClass::SendOnly, PeerOperation::SyncSend));
    assert!(!class_allows(
        PeerClass::AcceptSignedFrom,
        PeerOperation::SyncSend
    ));
    assert!(!class_allows(PeerClass::Unknown, PeerOperation::QueryOut));

    let mut links = ResolvedLinks::default();
    assert_eq!(carrier(&links, PeerOperation::SyncSend), None);
    assert!(LinkKind::Control.enabled_in(&links));

    links.send_only.enabled = true;
    assert_eq!(
        carrier(&links, PeerOperation::SyncSend),
        Some(LinkKind::SendOnly)
    );
    links.sync.enabled = true;
    assert_eq!(
        carrier(&links, PeerOperation::SyncSend),
        Some(LinkKind::Sync)
    );
}
