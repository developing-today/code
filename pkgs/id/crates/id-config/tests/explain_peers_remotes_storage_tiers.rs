//! ABI.md boundary audit (Run 250, `2027-01-01T15:22:36Z` / `2027-01-01T09:22:36-0600`).
//!
//! This Rust integration test exercises `id_config::explain` purely on the
//! native host side and does not export or call any Wasm32 guest symbols
//! (`plaza_*` in `pkgs/id/examples/roc-world/ABI.md` or `web_*` in
//! `pkgs/id/examples/roc-web-wasm/ABI.md`), nor the 3-callback native stdio ABI
//! (`roc_init`, `roc_update`, `roc_view` in `pkgs/id/examples/roc-stdio/platform.roc`).
//!
//! Audit result: no ABI signature, layout, ownership, or error-code drift found.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_config::explain;
use id_config::explain::{SOURCE_DEFAULT, SOURCE_DOCUMENT};

#[test]
fn explain_reports_peer_remote_storage_tier_and_namespace_sources() {
    let input = r#"{
        "schema_version": 1,
        "config_id": "cfg-exp-full",
        "revision": 1,
        "mode": "single-node",
        "protocol_versions": ["id/2"],
        "ceilings": {"max_hops": 4, "max_bytes": 1024, "max_time_ms": 5000, "max_fan_out": 4},
        "fanout": {
            "deadline_ms": 1500,
            "per_peer_timeout_ms": 1000,
            "remotes": [
                {"peer_id": "p1", "priority": 1},
                {"peer_id": "p2", "priority": 2, "timeout_ms": 2000, "scope": "explicit-scope"}
            ]
        },
        "peers": [
            {
                "peer_id": "p1",
                "class": "accept_signed_from",
                "operations": ["query.out"],
                "scope": "peer-scope",
                "policy_version": 1,
                "timeout_ms": 800,
                "overrides": {"query.out": {"adapter": "iroh", "timeout_ms": 700}}
            },
            {
                "peer_id": "p2",
                "class": "fully_trusted",
                "operations": ["query.out"],
                "policy_version": 2
            }
        ],
        "storage": {"local_store": {"sync_participation": "none", "durability": null}},
        "tiers": {"warm": {"retention": "14d", "placement": null}},
        "namespaces": {"registry": "handle:ops"}
    }"#;

    let exp = explain(input).unwrap();

    assert_eq!(
        exp.entry("peers[\"p1\"].overrides.query.out.adapter")
            .unwrap()
            .value,
        "iroh"
    );
    assert_eq!(
        exp.entry("peers[\"p1\"].overrides.query.out.timeout_ms")
            .unwrap()
            .value,
        "700"
    );

    // p1 remote inherits timeout and scope from peers["p1"].
    let r1_t = exp.entry("fanout.remotes[\"p1\"].timeout_ms").unwrap();
    assert_eq!(r1_t.value, "800");
    assert_eq!(r1_t.source, "peers[\"p1\"]");
    let r1_s = exp.entry("fanout.remotes[\"p1\"].scope").unwrap();
    assert_eq!(r1_s.value, "\"peer-scope\"");
    assert_eq!(r1_s.source, "peers[\"p1\"]");

    // p2 remote timeout 2000 is clamped to fanout.deadline_ms 1500.
    let r2_t = exp.entry("fanout.remotes[\"p2\"].timeout_ms").unwrap();
    assert_eq!(r2_t.value, "1500");
    assert_eq!(r2_t.source, "clamped:fanout.deadline_ms");
    assert_eq!(
        exp.entry("fanout.remotes[\"p2\"].scope").unwrap().source,
        SOURCE_DOCUMENT
    );

    // Explicit null keys report SOURCE_DEFAULT.
    assert_eq!(
        exp.entry("storage.local_store.durability").unwrap().source,
        SOURCE_DEFAULT
    );
    assert_eq!(
        exp.entry("storage.local_store.sync_participation")
            .unwrap()
            .source,
        SOURCE_DOCUMENT
    );
    assert_eq!(
        exp.entry("tiers.warm.placement").unwrap().source,
        SOURCE_DEFAULT
    );
    assert_eq!(
        exp.entry("tiers.warm.retention").unwrap().source,
        SOURCE_DOCUMENT
    );
    assert_eq!(
        exp.entry("namespaces.registry").unwrap().source,
        SOURCE_DOCUMENT
    );
}
