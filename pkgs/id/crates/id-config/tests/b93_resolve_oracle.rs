#![allow(clippy::unwrap_used, clippy::expect_used)]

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
fn resolve_applies_layers_in_fixed_order_and_narrows_ceilings() {
    let mut input = base_input();
    input.tenant = Some(LayerOverride {
        name: "tenant-a".to_owned(),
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
        name: "op-sync".to_owned(),
        behavior: Behavior {
            max_hops: Some(2),
            sync_scope: None,
            tier: None,
        },
        ceilings: CeilingOverride::default(),
    });

    let out = resolve(&input).unwrap();
    assert_eq!(out.behavior.max_hops, 2);
    assert_eq!(out.behavior.tier, Tier::Hot);
    assert_eq!(out.ceilings.max_hops, 4);
    assert_eq!(out.ceilings.max_fan_out, 4);
}

#[test]
fn resolve_rejects_ceiling_widening_and_resource_exceeded() {
    let mut widen = base_input();
    widen.tenant = Some(LayerOverride {
        name: "tenant-bad".to_owned(),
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
        name: "peer-bad".to_owned(),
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
fn resolve_enforces_authority_sync_scopes_and_rejects_empty_authority() {
    let mut empty = base_input();
    empty.authority_sync_scopes.clear();
    assert_eq!(resolve(&empty), Err(ResolveError::EmptyAuthority));

    let mut restricted = base_input();
    restricted.authority_sync_scopes = vec![SyncScope::Metadata];
    // Mode default constrains to Metadata when no explicit override demands Full.
    assert_eq!(
        resolve(&restricted).unwrap().behavior.sync_scope,
        SyncScope::Metadata
    );

    // Explicit scope override requesting Full outside authority rejects.
    restricted.tenant = Some(LayerOverride {
        name: "tenant-full".to_owned(),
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
