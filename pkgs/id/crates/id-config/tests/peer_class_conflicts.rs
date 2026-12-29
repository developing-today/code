#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeMap;

use id_config::{ConfigDocument, ConfigError, PeerClass, PeerEntry, PeerOperation};

fn base_doc() -> ConfigDocument {
    ConfigDocument::parse(
        r#"{
            "schema_version": 1,
            "config_id": "cfg-class-conflicts",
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

fn entry(class: PeerClass, ops: Vec<PeerOperation>, relay_granted: bool) -> PeerEntry {
    PeerEntry {
        peer_id: "peer-1".to_owned(),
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

#[test]
fn class_ceiling_conflicts_are_rejected_at_validate() {
    let conflicts = [
        entry(PeerClass::SendOnly, vec![], true),
        entry(PeerClass::AcceptSignedFrom, vec![], true),
        entry(PeerClass::Unknown, vec![], true),
        entry(PeerClass::FullyTrusted, vec![PeerOperation::Relay], false),
        entry(PeerClass::Unknown, vec![PeerOperation::QueryOut], false),
        entry(PeerClass::SendOnly, vec![PeerOperation::SyncAccept], false),
        entry(
            PeerClass::AcceptSignedFrom,
            vec![PeerOperation::SyncSend],
            false,
        ),
    ];
    for p in conflicts {
        let mut doc = base_doc();
        doc.peers.push(p);
        assert!(matches!(
            doc.validate(),
            Err(ConfigError::PeerClassConflict { .. })
        ));
    }
}

#[test]
fn valid_grants_for_each_peer_class_pass_validation() {
    let mut doc = base_doc();
    doc.peers = vec![
        PeerEntry {
            peer_id: "p-full".to_owned(),
            ..entry(
                PeerClass::FullyTrusted,
                vec![
                    PeerOperation::SyncAccept,
                    PeerOperation::SyncSend,
                    PeerOperation::QueryOut,
                    PeerOperation::QueryAnswer,
                    PeerOperation::Relay,
                ],
                true,
            )
        },
        PeerEntry {
            peer_id: "p-send".to_owned(),
            ..entry(
                PeerClass::SendOnly,
                vec![
                    PeerOperation::SyncSend,
                    PeerOperation::QueryOut,
                    PeerOperation::QueryAnswer,
                ],
                false,
            )
        },
        PeerEntry {
            peer_id: "p-accept".to_owned(),
            ..entry(
                PeerClass::AcceptSignedFrom,
                vec![
                    PeerOperation::SyncAccept,
                    PeerOperation::QueryOut,
                    PeerOperation::QueryAnswer,
                ],
                false,
            )
        },
        PeerEntry {
            peer_id: "p-unknown".to_owned(),
            ..entry(PeerClass::Unknown, vec![], false)
        },
    ];
    assert!(doc.validate().is_ok());
}
