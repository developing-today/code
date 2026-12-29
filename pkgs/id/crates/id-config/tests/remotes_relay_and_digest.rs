#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_config::{ConfigDocument, resolved_digest};

#[test]
fn relay_remote_succeeds_for_fully_trusted_relay_granted_peer_and_changes_digest() {
    let without_remotes = r#"{
        "schema_version": 1,
        "config_id": "cfg-relay-remote",
        "revision": 1,
        "mode": "single-node",
        "protocol_versions": ["id/2"],
        "ceilings": {
            "max_hops": 4,
            "max_bytes": 1024,
            "max_time_ms": 5000,
            "max_fan_out": 4
        },
        "peers": [{
            "peer_id": "relay-peer",
            "class": "fully_trusted",
            "operations": ["query.out", "relay"],
            "relay_granted": true,
            "policy_version": 1
        }]
    }"#;

    let with_remote = without_remotes.replace(
        "\"peers\":",
        "\"fanout\": {\"remotes\": [{\"peer_id\": \"relay-peer\", \"priority\": 1, \"relay\": true}]}, \"peers\":",
    );

    let res_a = ConfigDocument::parse(without_remotes)
        .unwrap()
        .resolve()
        .unwrap();
    let res_b = ConfigDocument::parse(&with_remote)
        .unwrap()
        .resolve()
        .unwrap();

    assert!(res_a.fanout.remotes.is_empty());
    assert_eq!(res_b.fanout.remotes.len(), 1);
    assert!(res_b.fanout.remotes[0].relay);
    assert_eq!(res_b.fanout.remotes[0].timeout_ms, Some(2_000));
    assert_ne!(
        resolved_digest(&res_a).unwrap(),
        resolved_digest(&res_b).unwrap()
    );
}
