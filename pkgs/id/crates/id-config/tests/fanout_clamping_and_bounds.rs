#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_config::{
    ConfigDocument, ConfigError, DEADLINE_MS_LIMIT, Fanout, PEER_BREADTH_LIMIT,
    PER_PEER_TIMEOUT_MS_LIMIT,
};

fn base_doc() -> ConfigDocument {
    ConfigDocument::parse(
        r#"{
            "schema_version": 1,
            "config_id": "cfg-fanout",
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

#[test]
fn fanout_defaults_and_timeout_clamping_to_deadline() {
    let def = Fanout::default();
    assert_eq!(def.deadline_ms, 5_000);
    assert_eq!(def.per_peer_timeout_ms, 2_000);
    assert_eq!(def.peer_breadth, 4);
    assert!(def.remotes.is_empty());

    let mut doc = base_doc();
    doc.fanout.deadline_ms = 1_200;
    doc.fanout.per_peer_timeout_ms = 5_000;
    let resolved = doc.resolve().unwrap();
    assert_eq!(resolved.fanout.deadline_ms, 1_200);
    assert_eq!(resolved.fanout.per_peer_timeout_ms, 1_200);
    assert!(!resolved.canonical_json().unwrap().contains("\"remotes\""));
}

#[test]
fn fanout_zero_and_above_limit_values_reject() {
    let cases: [(&str, fn(&mut Fanout)); 6] = [
        ("fanout.deadline_ms", |f| f.deadline_ms = 0),
        ("fanout.deadline_ms", |f| {
            f.deadline_ms = DEADLINE_MS_LIMIT + 1
        }),
        ("fanout.per_peer_timeout_ms", |f| f.per_peer_timeout_ms = 0),
        ("fanout.per_peer_timeout_ms", |f| {
            f.per_peer_timeout_ms = PER_PEER_TIMEOUT_MS_LIMIT + 1
        }),
        ("fanout.peer_breadth", |f| f.peer_breadth = 0),
        ("fanout.peer_breadth", |f| {
            f.peer_breadth = PEER_BREADTH_LIMIT + 1
        }),
    ];
    for (expected, mutate) in cases {
        let mut doc = base_doc();
        mutate(&mut doc.fanout);
        match doc.validate().unwrap_err() {
            ConfigError::OutOfRange { field, .. } => assert_eq!(field, expected),
            other => panic!("expected OutOfRange({expected}), got {other:?}"),
        }
    }
}
