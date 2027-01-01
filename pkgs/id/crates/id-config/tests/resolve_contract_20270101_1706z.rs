//! Contract tests for `id_config::resolve` (Refs #1831).
//!
//! Pins fixed layer precedence, monotonic ceiling narrowing,
//! ceiling-widening and resource-exceeded rejections, and
//! authority sync-scope enforcement.

use id_config::{
    Behavior, CeilingOverride, Ceilings, LayerOverride, Mode, ResolutionInput, ResolveError,
    SyncScope, Tier, resolve,
};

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
            max_bytes: 1_048_576,
            max_time_ms: 10_000,
            max_fan_out: 8,
        },
        authority_sync_scopes: vec![SyncScope::Metadata, SyncScope::Full],
    }
}

#[test]
fn resolve_narrows_ceilings_and_applies_later_behavior_layers() {
    let mut input = base_input();
    input.tenant = Some(LayerOverride {
        name: "tenant-1706z".to_owned(),
        behavior: Behavior {
            max_hops: Some(4),
            sync_scope: Some(SyncScope::Full),
            tier: Some(Tier::Hot),
        },
        ceilings: CeilingOverride {
            max_hops: Some(4),
            max_bytes: None,
            max_time_ms: None,
            max_fan_out: Some(4),
        },
    });
    input.operation = Some(LayerOverride {
        name: "op-sync-1706z".to_owned(),
        behavior: Behavior {
            max_hops: Some(2),
            sync_scope: None,
            tier: None,
        },
        ceilings: CeilingOverride::default(),
    });

    let out = resolve(&input);
    assert!(out.is_ok());
    if let Ok(resolved) = out {
        assert_eq!(resolved.behavior.max_hops, 2);
        assert_eq!(resolved.behavior.tier, Tier::Hot);
        assert_eq!(resolved.ceilings.max_hops, 4);
        assert_eq!(resolved.ceilings.max_fan_out, 4);
    }
}

#[test]
fn resolve_rejects_ceiling_widening_and_resource_exceeded() {
    let mut widen = base_input();
    widen.tenant = Some(LayerOverride {
        name: "tenant-widen".to_owned(),
        behavior: Behavior::default(),
        ceilings: CeilingOverride {
            max_hops: Some(7),
            ..CeilingOverride::default()
        },
    });
    assert!(matches!(
        resolve(&widen),
        Err(ResolveError::CeilingWidened { .. })
    ));

    let mut exceed = base_input();
    exceed.peer = Some(LayerOverride {
        name: "peer-exceed".to_owned(),
        behavior: Behavior {
            max_hops: Some(7),
            ..Behavior::default()
        },
        ceilings: CeilingOverride::default(),
    });
    assert!(matches!(
        resolve(&exceed),
        Err(ResolveError::ResourceExceeded { .. })
    ));
}

#[test]
fn resolve_rejects_empty_authority_and_out_of_scope_overrides() {
    let mut empty = base_input();
    empty.authority_sync_scopes.clear();
    assert_eq!(resolve(&empty), Err(ResolveError::EmptyAuthority));

    let mut restricted = base_input();
    restricted.authority_sync_scopes = vec![SyncScope::Metadata];
    let default_out = resolve(&restricted);
    assert!(default_out.is_ok());
    if let Ok(resolved) = default_out {
        assert_eq!(resolved.behavior.sync_scope, SyncScope::Metadata);
    }

    restricted.tenant = Some(LayerOverride {
        name: "tenant-out-of-scope".to_owned(),
        behavior: Behavior {
            sync_scope: Some(SyncScope::Full),
            ..Behavior::default()
        },
        ceilings: CeilingOverride::default(),
    });
    assert!(matches!(
        resolve(&restricted),
        Err(ResolveError::AuthorityExceeded { .. })
    ));
}
