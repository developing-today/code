#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Integration tests for `id_config::resolve` (Refs #10192).

use id_config::resolve::{LayerOverride, ResolutionInput, ResolveError, resolve};
use id_config::{Behavior, CeilingOverride, Ceilings, Mode, SyncScope, Tier};

fn base_input() -> ResolutionInput {
    ResolutionInput {
        deployment: Behavior::default(),
        mode: Mode::HostedTenant,
        tenant: None,
        peer: None,
        link: None,
        storage: None,
        operation: None,
        resource_ceiling: Ceilings {
            max_hops: 6,
            max_bytes: 1_000_000,
            max_time_ms: 10_000,
            max_fan_out: 16,
        },
        authority_sync_scopes: vec![SyncScope::Metadata, SyncScope::Full],
    }
}

#[test]
fn layered_resolve_narrows_ceilings_and_records_winning_provenance() {
    let mut input = base_input();
    input.tenant = Some(LayerOverride {
        name: "acme".to_owned(),
        behavior: Behavior {
            max_hops: Some(4),
            sync_scope: None,
            tier: Some(Tier::Hot),
        },
        ceilings: CeilingOverride {
            max_hops: Some(4),
            max_bytes: Some(500_000),
            max_time_ms: None,
            max_fan_out: None,
        },
    });
    input.peer = Some(LayerOverride {
        name: "peer-7".to_owned(),
        behavior: Behavior {
            max_hops: Some(2),
            sync_scope: Some(SyncScope::Metadata),
            tier: None,
        },
        ceilings: CeilingOverride {
            max_hops: Some(3),
            max_bytes: None,
            max_time_ms: None,
            max_fan_out: None,
        },
    });

    let resolved = resolve(&input).expect("layered resolve succeeds");
    assert_eq!(resolved.ceilings.max_hops, 3);
    assert_eq!(resolved.ceilings.max_bytes, 500_000);
    assert_eq!(resolved.behavior.max_hops, 2);
    assert_eq!(resolved.behavior.sync_scope, SyncScope::Metadata);
    assert_eq!(resolved.behavior.tier, Tier::Hot);
    assert_eq!(
        resolved.provenance.get("tier").map(String::as_str),
        Some("override:acme")
    );
}

#[test]
fn layered_resolve_rejects_ceiling_widening() {
    let mut input = base_input();
    input.tenant = Some(LayerOverride {
        name: "widener".to_owned(),
        behavior: Behavior::default(),
        ceilings: CeilingOverride {
            max_hops: Some(8),
            ..CeilingOverride::default()
        },
    });
    let err = resolve(&input).unwrap_err();
    assert!(matches!(
        err,
        ResolveError::CeilingWidened {
            field: "max_hops",
            attempted: 8,
            ceiling: 6,
            ..
        }
    ));
}

#[test]
fn layered_resolve_rejects_empty_scope_name() {
    let mut input = base_input();
    input.operation = Some(LayerOverride {
        name: "   ".to_owned(),
        behavior: Behavior::default(),
        ceilings: CeilingOverride::default(),
    });
    assert!(matches!(resolve(&input), Err(ResolveError::EmptyScope)));
}
