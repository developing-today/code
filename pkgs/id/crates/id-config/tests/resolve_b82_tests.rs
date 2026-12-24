#![allow(clippy::unwrap_used, clippy::expect_used)]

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
            max_fan_out: 10,
        },
        authority_sync_scopes: vec![SyncScope::Metadata, SyncScope::Full],
    }
}

#[test]
fn resolve_applies_mode_defaults_and_narrowing_layer() {
    let mut input = base_input();
    input.tenant = Some(LayerOverride {
        name: "tenant-alpha".to_owned(),
        behavior: Behavior {
            max_hops: Some(2),
            sync_scope: Some(SyncScope::Metadata),
            tier: Some(Tier::Cold),
        },
        ceilings: CeilingOverride {
            max_hops: Some(4),
            max_bytes: None,
            max_time_ms: Some(5_000),
            max_fan_out: None,
        },
    });
    let resolved = resolve(&input).unwrap();
    assert_eq!(resolved.behavior.max_hops, 2);
    assert_eq!(resolved.behavior.sync_scope, SyncScope::Metadata);
    assert_eq!(resolved.behavior.tier, Tier::Cold);
    assert_eq!(resolved.ceilings.max_hops, 4);
    assert_eq!(resolved.ceilings.max_time_ms, 5_000);
    assert!(!resolved.provenance.is_empty());
}

#[test]
fn resolve_rejects_empty_scope_name() {
    let mut input = base_input();
    input.tenant = Some(LayerOverride {
        name: String::new(),
        behavior: Behavior::default(),
        ceilings: CeilingOverride::default(),
    });
    assert_eq!(resolve(&input), Err(ResolveError::EmptyScope));
}

#[test]
fn resolve_rejects_ceiling_widening() {
    let mut input = base_input();
    input.peer = Some(LayerOverride {
        name: "peer-wide".to_owned(),
        behavior: Behavior::default(),
        ceilings: CeilingOverride {
            max_hops: Some(8),
            max_bytes: None,
            max_time_ms: None,
            max_fan_out: None,
        },
    });
    assert!(matches!(
        resolve(&input),
        Err(ResolveError::CeilingWidened { .. })
    ));
}
