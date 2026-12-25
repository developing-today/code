#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeMap;

use id_config::{
    ConfigDocument, Denial, LinkKind, Mode, PeerClass, PeerEntry, PeerOperation, QueryLink,
    SyncLink,
};

fn base_doc() -> ConfigDocument {
    ConfigDocument::parse(
        r#"{
            "schema_version": 1,
            "config_id": "cfg-decide",
            "revision": 1,
            "mode": "single-node",
            "protocol_versions": ["id/2"],
            "ceilings": {"max_hops": 6, "max_bytes": 1024, "max_time_ms": 5000, "max_fan_out": 4}
        }"#,
    )
    .unwrap()
}

#[test]
fn decide_separates_authorization_from_transport_carrier() {
    let mut doc = base_doc();
    doc.peers.push(PeerEntry {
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
    });
    // Links are all off by default: authorized but no carrier.
    let resolved = doc.resolve().unwrap();
    let d1 = resolved.decide("peer-1", PeerOperation::QueryOut, 0);
    assert_eq!(d1.authorization, Ok(()));
    assert_eq!(d1.carrier, None);
    assert!(!d1.allowed());

    // Enabling query + sync links carries QueryOut, but still denies unconfigured SyncAccept.
    doc.links.query = Some(QueryLink {
        enabled: Some(true),
        timeout_ms: None,
    });
    doc.links.sync = Some(SyncLink {
        enabled: Some(true),
        ..SyncLink::default()
    });
    let resolved_on = doc.resolve().unwrap();

    let d_ok = resolved_on.decide("peer-1", PeerOperation::QueryOut, 0);
    assert_eq!(d_ok.authorization, Ok(()));
    assert_eq!(d_ok.carrier, Some(LinkKind::Query));
    assert!(d_ok.allowed());

    let d_denied = resolved_on.decide("peer-1", PeerOperation::SyncAccept, 0);
    assert_eq!(d_denied.authorization, Err(Denial::NotConfigured));
    assert_eq!(d_denied.carrier, Some(LinkKind::Sync));
    assert!(!d_denied.allowed());

    // Changing mode never alters decide().
    doc.mode = Mode::FederatedRelay;
    let resolved_relay = doc.resolve().unwrap();
    assert_eq!(
        resolved_relay.decide("peer-1", PeerOperation::QueryOut, 0),
        d_ok
    );
    assert_eq!(
        resolved_relay.decide("peer-1", PeerOperation::SyncAccept, 0),
        d_denied
    );
}
