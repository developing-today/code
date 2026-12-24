#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeMap;

use id_config::{
    ConfigDocument, ConfigError, FanoutRemote, PER_PEER_TIMEOUT_MS_LIMIT, PeerClass, PeerEntry,
    PeerOperation,
};

fn base_doc() -> ConfigDocument {
    ConfigDocument::parse(
        r#"{
            "schema_version": 1,
            "config_id": "cfg-remotes-val",
            "revision": 1,
            "mode": "single-node",
            "protocol_versions": ["id/2"],
            "ceilings": {
                "max_hops": 4,
                "max_bytes": 1024,
                "max_time_ms": 5000,
                "max_fan_out": 4
            }
        }"#,
    )
    .unwrap()
}

fn peer(id: &str, class: PeerClass, ops: Vec<PeerOperation>, relay_granted: bool) -> PeerEntry {
    PeerEntry {
        peer_id: id.to_owned(),
        class,
        operations: ops,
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

fn remote(id: &str) -> FanoutRemote {
    FanoutRemote {
        peer_id: id.to_owned(),
        priority: 1,
        relay: false,
        timeout_ms: None,
        scope: None,
    }
}

#[test]
fn unknown_duplicate_and_unaskable_remotes_are_rejected() {
    let mut doc = base_doc();
    doc.fanout.remotes.push(remote("ghost"));
    assert!(matches!(
        doc.validate(),
        Err(ConfigError::UnknownRemotePeer(ref id)) if id == "ghost"
    ));

    let mut doc = base_doc();
    doc.peers.push(peer(
        "p1",
        PeerClass::FullyTrusted,
        vec![PeerOperation::QueryOut],
        false,
    ));
    doc.fanout.remotes.push(remote("p1"));
    doc.fanout.remotes.push(remote("p1"));
    assert!(matches!(
        doc.validate(),
        Err(ConfigError::DuplicateRemote(ref id)) if id == "p1"
    ));

    for (id, class, ops) in [
        ("p-send", PeerClass::SendOnly, vec![PeerOperation::QueryOut]),
        ("p-unk", PeerClass::Unknown, vec![]),
        (
            "p-noq",
            PeerClass::FullyTrusted,
            vec![PeerOperation::SyncSend],
        ),
        (
            "p-acc-noq",
            PeerClass::AcceptSignedFrom,
            vec![PeerOperation::SyncAccept],
        ),
    ] {
        let mut doc = base_doc();
        doc.peers.push(peer(id, class, ops, false));
        doc.fanout.remotes.push(remote(id));
        assert!(matches!(
            doc.validate(),
            Err(ConfigError::RemoteNotAskable { .. })
        ));
    }
}

#[test]
fn relay_timeout_and_scope_errors_on_remotes() {
    let mut doc = base_doc();
    doc.peers.push(peer(
        "p-norelay",
        PeerClass::FullyTrusted,
        vec![PeerOperation::QueryOut],
        false,
    ));
    let mut r = remote("p-norelay");
    r.relay = true;
    doc.fanout.remotes.push(r);
    assert!(matches!(
        doc.validate(),
        Err(ConfigError::RemoteRelayNotGranted(ref id)) if id == "p-norelay"
    ));

    for bad_timeout in [0, PER_PEER_TIMEOUT_MS_LIMIT + 1] {
        let mut doc = base_doc();
        doc.peers.push(peer(
            "p1",
            PeerClass::AcceptSignedFrom,
            vec![PeerOperation::QueryOut],
            false,
        ));
        let mut r = remote("p1");
        r.timeout_ms = Some(bad_timeout);
        doc.fanout.remotes.push(r);
        assert!(matches!(
            doc.validate(),
            Err(ConfigError::OutOfRange {
                field: "fanout.remotes[].timeout_ms",
                ..
            })
        ));
    }

    let mut doc = base_doc();
    doc.peers.push(peer(
        "p1",
        PeerClass::AcceptSignedFrom,
        vec![PeerOperation::QueryOut],
        false,
    ));
    let mut r = remote("p1");
    r.scope = Some("   ".to_owned());
    doc.fanout.remotes.push(r);
    assert!(matches!(
        doc.validate(),
        Err(ConfigError::EmptyRemoteScope(ref id)) if id == "p1"
    ));
}
