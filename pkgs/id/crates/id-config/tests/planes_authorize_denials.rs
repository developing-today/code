#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeMap;

use id_config::{Denial, PeerClass, PeerEntry, PeerOperation, authorize, class_allows};

fn make_peer(
    id: &str,
    class: PeerClass,
    ops: Vec<PeerOperation>,
    relay_granted: bool,
    valid_from: Option<&str>,
    expires_at: Option<&str>,
) -> PeerEntry {
    PeerEntry {
        peer_id: id.to_owned(),
        class,
        operations: ops,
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
fn class_allows_matrix_and_denial_names() {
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
    assert!(!class_allows(
        PeerClass::AcceptSignedFrom,
        PeerOperation::Relay
    ));

    assert_eq!(Denial::UnknownPeer.as_str(), "unknown_peer");
    assert_eq!(Denial::UnknownClass.as_str(), "unknown_class");
    assert_eq!(Denial::NotYetValid.as_str(), "not_yet_valid");
    assert_eq!(Denial::Expired.as_str(), "expired");
    assert_eq!(Denial::ClassForbids.as_str(), "class_forbids");
    assert_eq!(Denial::RelayNotGranted.as_str(), "relay_not_granted");
    assert_eq!(Denial::NotConfigured.as_str(), "not_configured");
}

#[test]
fn authorize_returns_every_denial_and_boundary_window_semantics() {
    // 2026-01-01T00:00:00Z = 1_767_225_600; +3600 = 1_767_229_200.
    let t_start = 1_767_225_600;
    let t_end = 1_767_229_200;
    let peers = vec![
        make_peer(
            "windowed",
            PeerClass::FullyTrusted,
            vec![PeerOperation::QueryOut],
            false,
            Some("2026-01-01T00:00:00Z"),
            Some("2026-01-01T01:00:00Z"),
        ),
        make_peer("unk", PeerClass::Unknown, vec![], false, None, None),
        make_peer(
            "send",
            PeerClass::SendOnly,
            vec![PeerOperation::SyncSend],
            false,
            None,
            None,
        ),
        make_peer(
            "norelay",
            PeerClass::FullyTrusted,
            vec![PeerOperation::QueryOut],
            false,
            None,
            None,
        ),
        make_peer(
            "relay-ok",
            PeerClass::FullyTrusted,
            vec![PeerOperation::Relay],
            true,
            None,
            None,
        ),
    ];

    assert_eq!(
        authorize(&peers, "missing", PeerOperation::QueryOut, t_start),
        Err(Denial::UnknownPeer)
    );
    assert_eq!(
        authorize(&peers, "windowed", PeerOperation::QueryOut, t_start - 1),
        Err(Denial::NotYetValid)
    );
    assert_eq!(
        authorize(&peers, "windowed", PeerOperation::QueryOut, t_start),
        Ok(())
    );
    assert_eq!(
        authorize(&peers, "windowed", PeerOperation::QueryOut, t_end),
        Err(Denial::Expired)
    );
    assert_eq!(
        authorize(&peers, "unk", PeerOperation::QueryOut, t_start),
        Err(Denial::UnknownClass)
    );
    assert_eq!(
        authorize(&peers, "send", PeerOperation::SyncAccept, t_start),
        Err(Denial::ClassForbids)
    );
    assert_eq!(
        authorize(&peers, "send", PeerOperation::Relay, t_start),
        Err(Denial::ClassForbids)
    );
    assert_eq!(
        authorize(&peers, "norelay", PeerOperation::Relay, t_start),
        Err(Denial::RelayNotGranted)
    );
    assert_eq!(
        authorize(&peers, "norelay", PeerOperation::SyncSend, t_start),
        Err(Denial::NotConfigured)
    );
    assert_eq!(
        authorize(&peers, "relay-ok", PeerOperation::Relay, t_start),
        Ok(())
    );
}
