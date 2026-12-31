#![allow(clippy::unwrap_used, clippy::expect_used)]
//! ABI.md Boundary Note (2026-12-31, Run 215):
//! - Audited against `pkgs/id/examples/roc-world/ABI.md`, `pkgs/id/examples/roc-world/platform.roc`,
//!   `pkgs/id/examples/roc-web-wasm/ABI.md`, `pkgs/id/examples/roc-web-wasm/platform.roc`,
//!   and `pkgs/id/examples/roc-stdio/platform.roc`.
//! - Pure Rust `id-config` integration test suite; declares no FFI exports,
//!   host shims, or Roc platform bindings (zero ABI drift).
//! - Refs #20792, Refs #20785.

use id_config::{
    ADVERTISED_OBJECT_STORE_ADAPTERS, ADVERTISED_STORE_ADAPTERS, CONFIG_SCHEMA_VERSION,
    ConfigDocument, SyncParticipation,
};

fn doc_with_storage(storage_json: &str) -> String {
    format!(
        r#"{{
            "schema_version": {CONFIG_SCHEMA_VERSION},
            "config_id": "cfg-storage-b86",
            "revision": 1,
            "mode": "single-node",
            "protocol_versions": ["id/1.0"],
            "ceilings": {{
                "max_hops": 2,
                "max_bytes": 4096,
                "max_time_ms": 3000,
                "max_fan_out": 4
            }},
            "storage": {storage_json}
        }}"#
    )
}

#[test]
fn advertised_adapters_and_sync_participation_wire_names() {
    assert!(ADVERTISED_STORE_ADAPTERS.iter().any(|a| a.name == "redb"));
    assert!(ADVERTISED_OBJECT_STORE_ADAPTERS.is_empty());
    assert_eq!(SyncParticipation::Full.as_str(), "full");
    assert_eq!(SyncParticipation::None.as_str(), "none");
}

#[test]
fn empty_storage_section_resolves_to_default_redb_fsync() {
    let resolved = ConfigDocument::parse(&doc_with_storage("{}"))
        .expect("empty storage valid")
        .resolve()
        .expect("resolve valid");
    assert!(resolved.storage.is_default());
    assert_eq!(resolved.storage.local_store.adapter, "redb");
    assert_eq!(resolved.storage.local_store.durability, "fsync");
}

#[test]
fn unadvertised_store_adapter_or_durability_fails_closed() {
    let bad_adapter = doc_with_storage(r#"{"local_store": {"adapter": "sqlite"}}"#);
    assert!(
        ConfigDocument::parse(&bad_adapter)
            .unwrap()
            .resolve()
            .is_err()
    );

    let bad_durability = doc_with_storage(r#"{"local_store": {"durability": "memory"}}"#);
    assert!(
        ConfigDocument::parse(&bad_durability)
            .unwrap()
            .resolve()
            .is_err()
    );

    let bad_object = doc_with_storage(r#"{"object_store": {"adapter": "s3"}}"#);
    assert!(
        ConfigDocument::parse(&bad_object)
            .unwrap()
            .resolve()
            .is_err()
    );
}
