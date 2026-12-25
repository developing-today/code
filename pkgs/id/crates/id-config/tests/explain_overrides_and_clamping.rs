#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_config::explain;
use id_config::explain::SOURCE_DOCUMENT;

#[test]
fn explain_tracks_ceiling_narrowing_clamping_cross_plane_defaults_and_extensions() {
    let input = r#"{
        "schema_version": 1,
        "config_id": "cfg-exp-ov",
        "revision": 1,
        "mode": "hosted-tenant",
        "protocol_versions": ["id/2"],
        "ceilings": {"max_hops": 6, "max_bytes": 4096, "max_time_ms": 10000, "max_fan_out": 8},
        "overrides": [
            {"scope": "b:tight", "ceilings": {"max_hops": 3}},
            {"scope": "a:loose", "ceilings": {"max_hops": 5}}
        ],
        "fanout": {"deadline_ms": 1000, "per_peer_timeout_ms": 2500},
        "extensions": {"example.com/tag": "alpha"}
    }"#;

    let exp = explain(input).unwrap();

    let max_hops = exp.entry("ceilings.max_hops").unwrap();
    assert_eq!(max_hops.value, "3");
    assert_eq!(max_hops.source, "override:b:tight");

    let per_peer = exp.entry("fanout.per_peer_timeout_ms").unwrap();
    assert_eq!(per_peer.value, "1000");
    assert_eq!(per_peer.source, "clamped:fanout.deadline_ms");

    let sync_scope = exp.entry("links.sync.sync_scope").unwrap();
    assert_eq!(sync_scope.value, "\"full\"");
    assert_eq!(sync_scope.source, "behavior.sync_scope");

    let query_timeout = exp.entry("links.query.timeout_ms").unwrap();
    assert_eq!(query_timeout.value, "1000");
    assert_eq!(query_timeout.source, "fanout.per_peer_timeout_ms");

    let ext = exp.entry("extensions.example.com/tag").unwrap();
    assert_eq!(ext.value, "\"alpha\"");
    assert_eq!(ext.source, "document (retained, not executed)");

    let deadline = exp.entry("fanout.deadline_ms").unwrap();
    assert_eq!(deadline.source, SOURCE_DOCUMENT);
}
