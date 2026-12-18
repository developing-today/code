#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_config::links::ResolvedLinks;
use id_config::peers::{PeerClass, PeerOperation};
use id_config::planes::{Denial, LinkKind, Plane, carrier, class_allows};

#[test]
fn plane_all_sections_round_trip_with_of_section() {
    assert_eq!(Plane::ALL.len(), 7);
    for plane in Plane::ALL {
        assert_eq!(Plane::of_section(plane.section()), Some(plane));
    }
    assert_eq!(Plane::of_section("ceilings"), None);
    assert_eq!(Plane::of_section("unknown"), None);
}

#[test]
fn link_kind_carriers_and_control_always_enabled() {
    assert_eq!(LinkKind::ALL.len(), 4);
    assert_eq!(LinkKind::Sync.as_str(), "sync");
    assert_eq!(LinkKind::Query.as_str(), "query");
    assert_eq!(LinkKind::SendOnly.as_str(), "send_only");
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
        LinkKind::carriers(PeerOperation::QueryOut),
        &[LinkKind::Query]
    );

    let defaults = ResolvedLinks::default();
    assert!(LinkKind::Control.enabled_in(&defaults));
    assert!(!LinkKind::Sync.enabled_in(&defaults));
    assert_eq!(carrier(&defaults, PeerOperation::SyncAccept), None);
}

#[test]
fn class_allows_enforces_trust_ceilings_and_denial_labels() {
    assert!(!class_allows(PeerClass::Unknown, PeerOperation::SyncAccept));
    assert!(!class_allows(PeerClass::Unknown, PeerOperation::SyncSend));
    assert!(class_allows(PeerClass::SendOnly, PeerOperation::SyncSend));
    assert!(!class_allows(
        PeerClass::SendOnly,
        PeerOperation::SyncAccept
    ));
    assert!(class_allows(
        PeerClass::AcceptSignedFrom,
        PeerOperation::SyncAccept
    ));
    assert!(class_allows(
        PeerClass::FullyTrusted,
        PeerOperation::QueryOut
    ));

    assert_eq!(Denial::UnknownPeer.as_str(), "unknown_peer");
    assert_eq!(Denial::Expired.as_str(), "expired");
    assert_eq!(Denial::ClassForbids.as_str(), "class_forbids");
}
