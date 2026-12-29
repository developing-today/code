#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeMap;

use id_config::{
    ConfigDocument, ConfigError, OperationOverride, PER_PEER_TIMEOUT_MS_LIMIT, PeerClass,
    PeerEntry, PeerOperation,
};

fn base_doc() -> ConfigDocument {
    ConfigDocument::parse(
        r#"{
            "schema_version": 1,
            "config_id": "cfg-peer-ov",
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

fn peer_with_override(
    ops: Vec<PeerOperation>,
    relay_granted: bool,
    op_key: PeerOperation,
    ov: OperationOverride,
) -> PeerEntry {
    let mut overrides = BTreeMap::new();
    overrides.insert(op_key, ov);
    PeerEntry {
        peer_id: "peer-ov".to_owned(),
        class: PeerClass::FullyTrusted,
        operations: ops,
        relay_granted,
        scope: None,
        policy_version: 1,
        valid_from: None,
        expires_at: None,
        timeout_ms: None,
        priority: None,
        overrides,
    }
}

#[test]
fn valid_override_kept_and_empty_override_pruned_at_resolve() {
    let mut doc = base_doc();
    let mut overrides = BTreeMap::new();
    overrides.insert(
        PeerOperation::QueryOut,
        OperationOverride {
            adapter: Some("iroh".to_owned()),
            timeout_ms: Some(1_500),
        },
    );
    overrides.insert(PeerOperation::SyncSend, OperationOverride::default());
    doc.peers.push(PeerEntry {
        peer_id: "peer-ov".to_owned(),
        class: PeerClass::FullyTrusted,
        operations: vec![PeerOperation::QueryOut, PeerOperation::SyncSend],
        relay_granted: false,
        scope: None,
        policy_version: 1,
        valid_from: None,
        expires_at: None,
        timeout_ms: None,
        priority: None,
        overrides,
    });

    let resolved = doc.resolve().unwrap();
    let entry = &resolved.peers[0];
    assert_eq!(entry.overrides.len(), 1);
    assert!(entry.overrides.contains_key(&PeerOperation::QueryOut));
    assert!(!entry.overrides.contains_key(&PeerOperation::SyncSend));
}

#[test]
fn invalid_overrides_rejected_with_specific_errors() {
    // Relay never accepts an override.
    let mut doc = base_doc();
    doc.peers.push(peer_with_override(
        vec![PeerOperation::Relay],
        true,
        PeerOperation::Relay,
        OperationOverride {
            adapter: Some("iroh".to_owned()),
            timeout_ms: None,
        },
    ));
    assert!(matches!(
        doc.validate(),
        Err(ConfigError::InvalidOperationOverride {
            operation: "relay",
            ..
        })
    ));

    // Ungranted operation cannot be overridden.
    let mut doc = base_doc();
    doc.peers.push(peer_with_override(
        vec![PeerOperation::SyncSend],
        false,
        PeerOperation::QueryOut,
        OperationOverride {
            adapter: Some("iroh".to_owned()),
            timeout_ms: None,
        },
    ));
    assert!(matches!(
        doc.validate(),
        Err(ConfigError::InvalidOperationOverride {
            operation: "query.out",
            ..
        })
    ));

    // Unadvertised adapter rejected.
    let mut doc = base_doc();
    doc.peers.push(peer_with_override(
        vec![PeerOperation::QueryOut],
        false,
        PeerOperation::QueryOut,
        OperationOverride {
            adapter: Some("tcp".to_owned()),
            timeout_ms: None,
        },
    ));
    assert!(matches!(
        doc.validate(),
        Err(ConfigError::UnadvertisedOverrideAdapter {
            operation: "query.out",
            ..
        })
    ));

    // Timeout out of range rejected.
    for bad in [0, PER_PEER_TIMEOUT_MS_LIMIT + 1] {
        let mut doc = base_doc();
        doc.peers.push(peer_with_override(
            vec![PeerOperation::QueryOut],
            false,
            PeerOperation::QueryOut,
            OperationOverride {
                adapter: None,
                timeout_ms: Some(bad),
            },
        ));
        assert!(matches!(
            doc.validate(),
            Err(ConfigError::OutOfRange {
                field: "peers[].overrides.timeout_ms",
                ..
            })
        ));
    }
}
