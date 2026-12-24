#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_config::resolve::{LayerOverride, ResolutionInput, ResolveError, resolve};
use id_config::{Behavior, CeilingOverride, Ceilings, Mode, SyncScope, Tier};

fn base_input() -> ResolutionInput {
    ResolutionInput {
        deployment: Behavior::default(),
        mode: Mode::SingleNode,
        tenant: None,
        peer: None,
        link: None,
        storage: None,
        operation: None,
        resource_ceiling: Ceilings {
            max_hops: 8,
            max_bytes: 16_384,
            max_time_ms: 5_000,
            max_fan_out: 16,
        },
        authority_sync_scopes: vec![SyncScope::Metadata, SyncScope::Full],
    }
}

#[test]
fn resolve_applies_mode_defaults_and_scoped_narrowing() {
    let mut input = base_input();
    input.tenant = Some(LayerOverride {
        name: "tenant:acme".to_owned(),
        behavior: Behavior {
            max_hops: Some(3),
            sync_scope: Some(SyncScope::Full),
            tier: Some(Tier::Warm),
        },
        ceilings: CeilingOverride {
            max_hops: Some(4),
            max_bytes: Some(8_192),
            max_time_ms: None,
            max_fan_out: None,
        },
    });

    let resolved = resolve(&input).unwrap();
    assert_eq!(resolved.behavior.max_hops, 3);
    assert_eq!(resolved.behavior.sync_scope, SyncScope::Full);
    assert_eq!(resolved.behavior.tier, Tier::Warm);
    assert_eq!(resolved.ceilings.max_hops, 4);
    assert_eq!(resolved.ceilings.max_bytes, 8_192);
    assert!(resolved.provenance.contains_key("max_hops"));
}

#[test]
fn resolve_rejects_ceiling_widening_in_narrower_scope() {
    let mut input = base_input();
    input.tenant = Some(LayerOverride {
        name: "tenant:acme".to_owned(),
        behavior: Behavior::default(),
        ceilings: CeilingOverride {
            max_hops: Some(12),
            max_bytes: None,
            max_time_ms: None,
            max_fan_out: None,
        },
    });

    let err = resolve(&input).unwrap_err();
    assert!(matches!(err, ResolveError::CeilingWidened { .. }));
}

#[test]
fn resolve_rejects_empty_scope_name_and_empty_authority() {
    let mut empty_scope = base_input();
    empty_scope.peer = Some(LayerOverride {
        name: "   ".to_owned(),
        behavior: Behavior::default(),
        ceilings: CeilingOverride::default(),
    });
    assert!(matches!(
        resolve(&empty_scope),
        Err(ResolveError::EmptyScope)
    ));

    let mut empty_auth = base_input();
    empty_auth.authority_sync_scopes.clear();
    assert!(matches!(
        resolve(&empty_auth),
        Err(ResolveError::EmptyAuthority)
    ));
}

#[test]
fn resolve_rejects_sync_scope_outside_authority_plane() {
    let mut input = base_input();
    input.authority_sync_scopes = vec![SyncScope::Metadata];
    input.tenant = Some(LayerOverride {
        name: "tenant:restricted".to_owned(),
        behavior: Behavior {
            max_hops: None,
            sync_scope: Some(SyncScope::Full),
            tier: None,
        },
        ceilings: CeilingOverride::default(),
    });

    let err = resolve(&input).unwrap_err();
    assert!(matches!(err, ResolveError::AuthorityExceeded { .. }));
}
