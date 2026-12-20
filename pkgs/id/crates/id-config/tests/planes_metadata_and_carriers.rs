#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_config::{
    LinkKind, Links, PeerOperation, Plane, QueryLink, SendOnlyLink, SyncLink, carrier,
};

#[test]
fn plane_all_sections_and_lookup_roundtrip() {
    assert_eq!(Plane::ALL.len(), 7);
    for plane in Plane::ALL {
        assert_eq!(Plane::of_section(plane.section()), Some(plane));
    }
    for non_plane in [
        "schema_version",
        "config_id",
        "ceilings",
        "gates",
        "behavior",
        "extensions",
    ] {
        assert_eq!(Plane::of_section(non_plane), None);
    }
}

#[test]
fn link_kind_carriers_and_preference_order() {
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
    assert_eq!(
        LinkKind::carriers(PeerOperation::QueryAnswer),
        &[LinkKind::Query]
    );
    assert_eq!(LinkKind::carriers(PeerOperation::Relay), &[LinkKind::Query]);

    // Control is always enabled even when all configurable links are off.
    let all_off = Links::default().resolved();
    assert!(LinkKind::Control.enabled_in(&all_off));
    assert_eq!(carrier(&all_off, PeerOperation::SyncSend), None);

    // SendOnly carries SyncSend when Sync is off.
    let send_only_on = Links {
        send_only: Some(SendOnlyLink {
            enabled: Some(true),
            ..SendOnlyLink::default()
        }),
        ..Links::default()
    }
    .resolved();
    assert_eq!(
        carrier(&send_only_on, PeerOperation::SyncSend),
        Some(LinkKind::SendOnly)
    );

    // When both Sync and SendOnly are enabled, Sync is preferred.
    let both_on = Links {
        sync: Some(SyncLink {
            enabled: Some(true),
            ..SyncLink::default()
        }),
        send_only: Some(SendOnlyLink {
            enabled: Some(true),
            ..SendOnlyLink::default()
        }),
        query: Some(QueryLink {
            enabled: Some(true),
            timeout_ms: None,
        }),
        control: None,
    }
    .resolved();
    assert_eq!(
        carrier(&both_on, PeerOperation::SyncSend),
        Some(LinkKind::Sync)
    );
    assert_eq!(
        carrier(&both_on, PeerOperation::QueryOut),
        Some(LinkKind::Query)
    );
}
