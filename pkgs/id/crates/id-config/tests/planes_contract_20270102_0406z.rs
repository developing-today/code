//! End-to-end contract tests for `id_config::planes` (plane metadata, link
//! carrier mapping, `class_allows` ceilings, `Denial` predicates, and composed
//! `ResolvedConfig::decide` / `authorize_nanos` evaluation).
//!
//! Refs #10194.
//! Refs #9111.

use id_config::{
    ConfigDocument, ConfigError, Denial, LinkKind, PeerClass, PeerOperation, Plane, authorize,
    carrier, class_allows,
};

#[test]
fn plane_sections_link_carriers_and_denial_predicates_are_stable() {
    assert_eq!(Plane::ALL.len(), 7);
    for plane in Plane::ALL {
        assert_eq!(Plane::of_section(plane.section()), Some(plane));
    }
    assert_eq!(Plane::of_section("ceilings"), None);
    assert_eq!(Plane::of_section("unknown"), None);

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
        LinkKind::carriers(PeerOperation::Relay),
        &[LinkKind::Query]
    );

    assert!(Denial::NotYetValid.is_temporal());
    assert!(Denial::Expired.is_temporal());
    assert!(!Denial::ClassForbids.is_temporal());
    assert!(Denial::UnknownPeer.is_unknown());
    assert!(Denial::UnknownClass.is_unknown());
    assert!(!Denial::NotConfigured.is_unknown());
    assert_eq!(Denial::RelayNotGranted.as_str(), "relay_not_granted");

    // Class ceiling matrix
    assert!(!class_allows(PeerClass::Unknown, PeerOperation::QueryOut));
    assert!(class_allows(PeerClass::FullyTrusted, PeerOperation::Relay));
    assert!(!class_allows(
        PeerClass::SendOnly,
        PeerOperation::SyncAccept
    ));
    assert!(class_allows(PeerClass::SendOnly, PeerOperation::SyncSend));
    assert!(!class_allows(
        PeerClass::AcceptSignedFrom,
        PeerOperation::SyncSend
    ));
    assert!(class_allows(
        PeerClass::AcceptSignedFrom,
        PeerOperation::SyncAccept
    ));
}

#[test]
fn composed_decide_checks_peer_authorization_and_link_carrier_independently()
-> Result<(), ConfigError> {
    let resolved = ConfigDocument::parse(
        r#"{
            "schema_version": 1,
            "peers": [
                {
                    "peer_id": "peer-trusted",
                    "class": "fully_trusted",
                    "operations": ["sync.send", "query.out"],
                    "relay_granted": true,
                    "policy_version": 1,
                    "valid_from": "2027-01-01T00:00:00Z",
                    "expires_at": "2027-01-02T00:00:00Z"
                },
                {
                    "peer_id": "peer-norelay",
                    "class": "fully_trusted",
                    "operations": ["sync.send"],
                    "relay_granted": false,
                    "policy_version": 1
                }
            ],
            "links": {
                "sync": { "enabled": false },
                "query": { "enabled": true },
                "send_only": { "enabled": true }
            }
        }"#,
    )?
    .resolve()?;

    let in_window: i64 = 1_798_761_600 + 3_600; // 2027-01-01T01:00:00Z
    let before_window: i64 = 1_798_761_600 - 1; // 2026-12-31T23:59:59Z
    let at_expiry: i64 = 1_798_848_000; // 2027-01-02T00:00:00Z (exclusive)

    // Control link is always on; sync is off, send_only is on -> SyncSend rides SendOnly.
    assert!(LinkKind::Control.enabled_in(&resolved.links));
    assert!(!LinkKind::Sync.enabled_in(&resolved.links));
    assert_eq!(
        carrier(&resolved.links, PeerOperation::SyncSend),
        Some(LinkKind::SendOnly)
    );
    assert_eq!(carrier(&resolved.links, PeerOperation::SyncAccept), None);

    let send_decision = resolved.decide("peer-trusted", PeerOperation::SyncSend, in_window);
    assert!(send_decision.allowed());
    assert!(send_decision.is_authorized());
    assert!(send_decision.has_carrier());
    assert!(!send_decision.is_transport_blocked());
    assert_eq!(send_decision.denial(), None);
    assert_eq!(send_decision.carrier, Some(LinkKind::SendOnly));

    let relay_decision = resolved.decide("peer-trusted", PeerOperation::Relay, in_window);
    assert!(relay_decision.allowed());
    assert_eq!(relay_decision.carrier, Some(LinkKind::Query));

    // Temporal boundaries: valid_from inclusive, expires_at exclusive.
    assert_eq!(
        authorize(
            &resolved.peers,
            "peer-trusted",
            PeerOperation::QueryOut,
            before_window
        ),
        Err(Denial::NotYetValid)
    );
    assert_eq!(
        authorize(
            &resolved.peers,
            "peer-trusted",
            PeerOperation::QueryOut,
            at_expiry
        ),
        Err(Denial::Expired)
    );

    // Relay denied when relay_granted is false even on fully_trusted peer.
    let no_relay = resolved.decide("peer-norelay", PeerOperation::Relay, in_window);
    assert!(!no_relay.allowed());
    assert_eq!(no_relay.denial(), Some(Denial::RelayNotGranted));

    // Unknown peer denied as UnknownPeer.
    let ghost = resolved.decide("unknown-peer", PeerOperation::QueryOut, in_window);
    assert!(!ghost.allowed());
    assert_eq!(ghost.denial(), Some(Denial::UnknownPeer));

    // Authorized peer operation whose carrier is disabled reports transport-blocked.
    let no_sync_carrier = ConfigDocument::parse(
        r#"{
            "schema_version": 1,
            "peers": [
                {
                    "peer_id": "p-in",
                    "class": "accept_signed_from",
                    "operations": ["sync.accept"],
                    "policy_version": 1
                }
            ],
            "links": {
                "sync": { "enabled": false }
            }
        }"#,
    )?
    .resolve()?;
    let blocked = no_sync_carrier.decide("p-in", PeerOperation::SyncAccept, in_window);
    assert!(!blocked.allowed());
    assert!(blocked.is_authorized());
    assert!(!blocked.has_carrier());
    assert!(blocked.is_transport_blocked());
    Ok(())
}
