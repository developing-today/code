#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! Integration tests for `id_config::resolve` layered plane precedence,
//! provenance tracking, and authority sync-scope defaults.
//!
//! ABI drift audit (2026-12-25): pure Rust configuration tests with no FFI
//! exports or Roc platform ABI surface (verified against
//! `pkgs/id/examples/roc-world/ABI.md`, `pkgs/id/examples/roc-web-wasm/ABI.md`,
//! and `pkgs/id/examples/roc-stdio/platform.roc`).

use id_config::{
    Behavior, CeilingOverride, Ceilings, LayerOverride, Mode, ResolutionInput, SyncScope, Tier,
    resolve,
};

fn layer(name: &str, behavior: Behavior) -> LayerOverride {
    LayerOverride {
        name: name.to_owned(),
        behavior,
        ceilings: CeilingOverride::default(),
    }
}

#[test]
fn layered_precedence_applies_in_fixed_plane_order_and_tracks_provenance() {
    let input = ResolutionInput {
        deployment: Behavior {
            max_hops: Some(2),
            sync_scope: Some(SyncScope::Full),
            tier: Some(Tier::Hot),
        },
        mode: Mode::SingleNode,
        tenant: Some(layer(
            "tenant:acme",
            Behavior {
                max_hops: Some(4),
                sync_scope: Some(SyncScope::Full),
                tier: None,
            },
        )),
        peer: Some(layer(
            "peer:p1",
            Behavior {
                max_hops: Some(2),
                sync_scope: None,
                tier: Some(Tier::Warm),
            },
        )),
        link: Some(layer(
            "link:sync",
            Behavior {
                max_hops: None,
                sync_scope: Some(SyncScope::Metadata),
                tier: None,
            },
        )),
        storage: Some(layer(
            "storage:local",
            Behavior {
                max_hops: None,
                sync_scope: None,
                tier: Some(Tier::Hot),
            },
        )),
        operation: Some(layer(
            "op:query",
            Behavior {
                max_hops: Some(3),
                sync_scope: None,
                tier: None,
            },
        )),
        resource_ceiling: Ceilings {
            max_hops: 5,
            max_bytes: 1024,
            max_time_ms: 5000,
            max_fan_out: 4,
        },
        authority_sync_scopes: vec![SyncScope::Metadata, SyncScope::Full],
    };

    let out = resolve(&input).unwrap();
    assert_eq!(out.behavior.max_hops, 3);
    assert_eq!(out.behavior.sync_scope, SyncScope::Metadata);
    assert_eq!(out.behavior.tier, Tier::Hot);
    assert_eq!(
        out.provenance.get("max_hops").map(String::as_str),
        Some("override:op:query")
    );
    assert_eq!(
        out.provenance.get("sync_scope").map(String::as_str),
        Some("override:link:sync")
    );
    assert_eq!(
        out.provenance.get("tier").map(String::as_str),
        Some("override:storage:local")
    );
}

#[test]
fn mode_default_outside_authority_constrains_to_authority_default() {
    let input = ResolutionInput {
        deployment: Behavior::default(),
        mode: Mode::HostedTenant, // defaults to SyncScope::Full
        tenant: None,
        peer: None,
        link: None,
        storage: None,
        operation: None,
        resource_ceiling: Ceilings {
            max_hops: 5,
            max_bytes: 1024,
            max_time_ms: 5000,
            max_fan_out: 4,
        },
        authority_sync_scopes: vec![SyncScope::Metadata],
    };

    let out = resolve(&input).unwrap();
    assert_eq!(out.behavior.sync_scope, SyncScope::Metadata);
    assert_eq!(
        out.provenance.get("sync_scope").map(String::as_str),
        Some("authority:default")
    );
}
