//! Integration contract tests for `id_config::planes` (Refs #4403).
//!
//! Locks plane ordering and section lookup, link-kind names and carrier
//! preferences, and denial classification helpers without modifying any
//! production code.

use id_config::PeerOperation;
use id_config::planes::{Denial, LinkKind, Plane};

#[test]
fn plane_all_sections_roundtrip_and_reject_document_wide_keys() {
    assert_eq!(Plane::ALL.len(), 7);
    assert_eq!(
        Plane::ALL.map(Plane::section),
        [
            "mode",
            "peers",
            "links",
            "storage",
            "tiers",
            "fanout",
            "namespaces",
        ]
    );
    for plane in Plane::ALL {
        assert_eq!(Plane::of_section(plane.section()), Some(plane));
    }
    for non_plane in ["identity", "version", "ceilings", "gates", "extensions", ""] {
        assert_eq!(Plane::of_section(non_plane), None);
    }
}

#[test]
fn link_kind_names_and_carrier_preference_orders() {
    assert_eq!(LinkKind::ALL.len(), 4);
    assert_eq!(
        LinkKind::ALL.map(LinkKind::as_str),
        ["sync", "query", "send_only", "control"]
    );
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
    assert_eq!(
        LinkKind::carriers(PeerOperation::QueryAnswer),
        &[LinkKind::Query]
    );
    assert_eq!(
        LinkKind::carriers(PeerOperation::Relay),
        &[LinkKind::Query]
    );
    for op in [
        PeerOperation::SyncAccept,
        PeerOperation::SyncSend,
        PeerOperation::QueryOut,
        PeerOperation::QueryAnswer,
        PeerOperation::Relay,
    ] {
        assert!(!LinkKind::carriers(op).contains(&LinkKind::Control));
    }
}

#[test]
fn denial_names_and_classification_helpers_agree() {
    let cases = [
        (Denial::UnknownPeer, "unknown_peer", false, true),
        (Denial::UnknownClass, "unknown_class", false, true),
        (Denial::NotYetValid, "not_yet_valid", true, false),
        (Denial::Expired, "expired", true, false),
        (Denial::ClassForbids, "class_forbids", false, false),
        (Denial::RelayNotGranted, "relay_not_granted", false, false),
        (Denial::NotConfigured, "not_configured", false, false),
    ];
    for (denial, label, temporal, unknown) in cases {
        assert_eq!(denial.as_str(), label);
        assert_eq!(denial.is_temporal(), temporal);
        assert_eq!(denial.is_unknown(), unknown);
    }
}
