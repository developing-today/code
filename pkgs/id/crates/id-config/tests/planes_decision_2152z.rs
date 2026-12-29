//! Additive nanosecond validity-window, denial-precedence, and PlaneDecision tests for `id-config` (Refs #10178).

use std::collections::BTreeMap;

use id_config::{
    Denial, LinkKind, PeerClass, PeerEntry, PeerOperation, PlaneDecision, authorize,
    authorize_nanos, class_allows,
};

fn peer(
    id: &str,
    class: PeerClass,
    operations: Vec<PeerOperation>,
    relay_granted: bool,
    valid_from: Option<&str>,
    expires_at: Option<&str>,
) -> PeerEntry {
    PeerEntry {
        peer_id: id.to_owned(),
        class,
        operations,
        relay_granted,
        scope: None,
        policy_version: 1,
        valid_from: valid_from.map(str::to_owned),
        expires_at: expires_at.map(str::to_owned),
        timeout_ms: None,
        priority: None,
        overrides: BTreeMap::new(),
    }
}

#[test]
fn authorize_nanos_enforces_inclusive_start_and_exclusive_expiry() {
    // 2026-01-01T00:00:00Z = 1_767_225_600s; 2026-01-01T00:00:10Z = 1_767_225_610s.
    let start_ns: i128 = 1_767_225_600_i128 * 1_000_000_000;
    let end_ns: i128 = 1_767_225_610_i128 * 1_000_000_000;

    let peers = vec![peer(
        "peer-a",
        PeerClass::FullyTrusted,
        vec![PeerOperation::SyncSend],
        false,
        Some("2026-01-01T00:00:00Z"),
        Some("2026-01-01T00:00:10Z"),
    )];

    assert_eq!(
        authorize_nanos(&peers, "peer-a", PeerOperation::SyncSend, start_ns - 1),
        Err(Denial::NotYetValid)
    );
    assert_eq!(
        authorize_nanos(&peers, "peer-a", PeerOperation::SyncSend, start_ns),
        Ok(())
    );
    assert_eq!(
        authorize_nanos(&peers, "peer-a", PeerOperation::SyncSend, end_ns - 1),
        Ok(())
    );
    assert_eq!(
        authorize_nanos(&peers, "peer-a", PeerOperation::SyncSend, end_ns),
        Err(Denial::Expired)
    );
}

#[test]
fn authorize_enforces_denial_precedence_and_relay_grant_rules() {
    let peers = vec![
        peer(
            "unknown-class",
            PeerClass::Unknown,
            vec![PeerOperation::QueryOut],
            false,
            None,
            None,
        ),
        peer(
            "trusted-no-relay",
            PeerClass::FullyTrusted,
            vec![PeerOperation::Relay, PeerOperation::QueryOut],
            false,
            None,
            None,
        ),
        peer(
            "send-only",
            PeerClass::SendOnly,
            vec![PeerOperation::SyncSend],
            true,
            None,
            None,
        ),
    ];

    assert_eq!(
        authorize(&peers, "missing", PeerOperation::QueryOut, 1_767_225_605),
        Err(Denial::UnknownPeer)
    );
    assert_eq!(
        authorize(
            &peers,
            "unknown-class",
            PeerOperation::QueryOut,
            1_767_225_605
        ),
        Err(Denial::UnknownClass)
    );
    assert_eq!(
        authorize(
            &peers,
            "trusted-no-relay",
            PeerOperation::Relay,
            1_767_225_605
        ),
        Err(Denial::RelayNotGranted)
    );
    assert_eq!(
        authorize(
            &peers,
            "trusted-no-relay",
            PeerOperation::SyncSend,
            1_767_225_605
        ),
        Err(Denial::NotConfigured)
    );
    assert_eq!(
        authorize(&peers, "send-only", PeerOperation::Relay, 1_767_225_605),
        Err(Denial::ClassForbids)
    );
    assert_eq!(
        authorize(
            &peers,
            "send-only",
            PeerOperation::SyncAccept,
            1_767_225_605
        ),
        Err(Denial::ClassForbids)
    );
    assert_eq!(
        authorize(&peers, "send-only", PeerOperation::SyncSend, 1_767_225_605),
        Ok(())
    );

    assert!(Denial::NotYetValid.is_temporal());
    assert!(Denial::Expired.is_temporal());
    assert!(!Denial::RelayNotGranted.is_temporal());
    assert!(Denial::UnknownPeer.is_unknown());
    assert!(Denial::UnknownClass.is_unknown());
    assert!(!Denial::NotConfigured.is_unknown());
}

#[test]
fn class_allows_and_plane_decision_cover_authorization_vs_transport() {
    assert!(!class_allows(PeerClass::Unknown, PeerOperation::SyncSend));
    assert!(class_allows(PeerClass::FullyTrusted, PeerOperation::Relay));
    assert!(!class_allows(PeerClass::SendOnly, PeerOperation::Relay));
    assert!(!class_allows(
        PeerClass::AcceptSignedFrom,
        PeerOperation::Relay
    ));

    let allowed = PlaneDecision {
        authorization: Ok(()),
        carrier: Some(LinkKind::Sync),
    };
    assert!(allowed.allowed());
    assert!(allowed.is_authorized());
    assert!(allowed.has_carrier());
    assert_eq!(allowed.denial(), None);
    assert!(!allowed.is_transport_blocked());

    let transport_blocked = PlaneDecision {
        authorization: Ok(()),
        carrier: None,
    };
    assert!(!transport_blocked.allowed());
    assert!(transport_blocked.is_authorized());
    assert!(!transport_blocked.has_carrier());
    assert_eq!(transport_blocked.denial(), None);
    assert!(transport_blocked.is_transport_blocked());

    let denied = PlaneDecision {
        authorization: Err(Denial::RelayNotGranted),
        carrier: Some(LinkKind::Query),
    };
    assert!(!denied.allowed());
    assert!(!denied.is_authorized());
    assert!(denied.has_carrier());
    assert_eq!(denied.denial(), Some(Denial::RelayNotGranted));
    assert!(!denied.is_transport_blocked());
}
