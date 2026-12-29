#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! Additive integration tests for `id-config` fanout boundary acceptance,
//! canonical JSON determinism, and per-peer timeout clamping.

use id_config::{ConfigDocument, DEADLINE_MS_LIMIT, PEER_BREADTH_LIMIT, PER_PEER_TIMEOUT_MS_LIMIT};

fn doc_with_fanout(
    deadline_ms: u64,
    per_peer_timeout_ms: u64,
    peer_breadth: u32,
) -> ConfigDocument {
    let mut doc = ConfigDocument::parse(
        r#"{
            "schema_version": 1,
            "config_id": "cfg-scale-0952z",
            "revision": 1,
            "mode": "single-node",
            "protocol_versions": ["id/2"],
            "ceilings": {
                "max_hops": 4,
                "max_bytes": 4096,
                "max_time_ms": 10000,
                "max_fan_out": 8
            }
        }"#,
    )
    .unwrap();
    doc.fanout.deadline_ms = deadline_ms;
    doc.fanout.per_peer_timeout_ms = per_peer_timeout_ms;
    doc.fanout.peer_breadth = peer_breadth;
    doc
}

#[test]
fn fanout_accepts_exact_min_and_max_limits() {
    let min_doc = doc_with_fanout(1, 1, 1);
    let min_resolved = min_doc.resolve().unwrap();
    assert_eq!(min_resolved.fanout.deadline_ms, 1);
    assert_eq!(min_resolved.fanout.per_peer_timeout_ms, 1);
    assert_eq!(min_resolved.fanout.peer_breadth, 1);

    let max_doc = doc_with_fanout(
        DEADLINE_MS_LIMIT,
        PER_PEER_TIMEOUT_MS_LIMIT,
        PEER_BREADTH_LIMIT,
    );
    let max_resolved = max_doc.resolve().unwrap();
    assert_eq!(max_resolved.fanout.deadline_ms, DEADLINE_MS_LIMIT);
    assert_eq!(
        max_resolved.fanout.per_peer_timeout_ms,
        PER_PEER_TIMEOUT_MS_LIMIT.min(DEADLINE_MS_LIMIT)
    );
    assert_eq!(max_resolved.fanout.peer_breadth, PEER_BREADTH_LIMIT);
}

#[test]
fn resolved_canonical_json_is_deterministic_across_equal_configs() {
    let a = doc_with_fanout(2_500, 3_000, 4).resolve().unwrap();
    let b = doc_with_fanout(2_500, 2_500, 4).resolve().unwrap();

    // Because per_peer_timeout_ms clamps to deadline_ms, both resolve identically.
    assert_eq!(a.fanout.per_peer_timeout_ms, 2_500);
    assert_eq!(a.canonical_json().unwrap(), b.canonical_json().unwrap());
}
