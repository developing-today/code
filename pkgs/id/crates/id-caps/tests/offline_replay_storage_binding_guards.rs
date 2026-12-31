//! Defensive offline-replay verification guards for `id_caps::storage_binding`.
//!
//! Covers compliant launch-readiness binding, durability downgrade rejection,
//! missing required binding shortfalls, and fail-closed TOML parsing for
//! unknown backends and undeclared binding targets.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_caps::storage_binding::{bind_storage_needs, storage_plane_from_toml};
use id_caps::storage_needs::storage_needs_from_app_toml;

const APP_TOML: &str = r#"
[storage.needs.match_log]
kind = "durable_journal"
scope = "world_run"
ordering = "strict_chain"
max_entry_bytes = 16384
retention = "forever"
durability = "replicated_quorum"

[storage.needs.prefs]
kind = "kv_scoped"
scope = "world_user"
max_bytes = 65536
atomic_batch = true
required = false
"#;

const COMPLIANT_PLANE_TOML: &str = r#"
[storage.stores.hub_pg]
backend = "postgres"
kinds = ["durable_journal", "kv_scoped"]
orderings = ["strict_chain"]
durability = "replicated_quorum"
atomic_batch = true

[storage.bindings]
match_log = "hub_pg"
prefs = "hub_pg"
"#;

#[test]
fn complete_compliant_plane_is_launch_ready_with_zero_shortfalls() {
    let needs = storage_needs_from_app_toml(APP_TOML).expect("app needs parse");
    let plane = storage_plane_from_toml(COMPLIANT_PLANE_TOML).expect("plane parses");
    let report = bind_storage_needs(&needs, &plane);

    assert!(report.is_launch_ready(&needs));
    assert_eq!(report.shortfall_count(), 0);
    assert!(report.orphan_bindings.is_empty());
    assert_eq!(report.bound_store("match_log"), Some("hub_pg"));
    assert_eq!(report.bound_store("prefs"), Some("hub_pg"));
}

#[test]
fn durability_downgrade_fails_launch_readiness() {
    let downgraded_plane = r#"
[storage.stores.hub_pg]
backend = "postgres"
kinds = ["durable_journal", "kv_scoped"]
orderings = ["strict_chain"]
durability = "ephemeral"
atomic_batch = true

[storage.bindings]
match_log = "hub_pg"
prefs = "hub_pg"
"#;

    let needs = storage_needs_from_app_toml(APP_TOML).expect("app needs parse");
    let plane = storage_plane_from_toml(downgraded_plane).expect("plane parses");
    let report = bind_storage_needs(&needs, &plane);

    assert!(!report.is_launch_ready(&needs));
    assert!(report.shortfall_count() > 0);
}

#[test]
fn missing_required_binding_blocks_launch_readiness() {
    let missing_required_plane = r#"
[storage.stores.hub_pg]
backend = "postgres"
kinds = ["durable_journal", "kv_scoped"]
orderings = ["strict_chain"]
durability = "replicated_quorum"
atomic_batch = true

[storage.bindings]
prefs = "hub_pg"
"#;

    let needs = storage_needs_from_app_toml(APP_TOML).expect("app needs parse");
    let plane = storage_plane_from_toml(missing_required_plane).expect("plane parses");
    let report = bind_storage_needs(&needs, &plane);

    assert!(!report.is_launch_ready(&needs));
    assert!(report.shortfall_count() > 0);
    assert_eq!(report.bound_store("match_log"), None);
}

#[test]
fn invalid_backend_and_unknown_store_reference_fail_closed() {
    let invalid_backend = r#"
[storage.stores.bad_store]
backend = "nonexistent_backend"
kinds = ["durable_journal"]
durability = "replicated_quorum"

[storage.bindings]
match_log = "bad_store"
"#;
    assert!(storage_plane_from_toml(invalid_backend).is_err());

    let unknown_store_binding = r#"
[storage.stores.hub_pg]
backend = "postgres"
kinds = ["durable_journal"]
orderings = ["strict_chain"]
durability = "replicated_quorum"

[storage.bindings]
match_log = "ghost_store"
"#;
    assert!(storage_plane_from_toml(unknown_store_binding).is_err());
}
