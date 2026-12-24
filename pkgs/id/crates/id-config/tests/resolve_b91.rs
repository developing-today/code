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
            max_hops: 5,
            max_bytes: 1_048_576,
            max_time_ms: 10_000,
            max_fan_out: 8,
        },
        authority_sync_scopes: vec![SyncScope::Metadata, SyncScope::Full],
    }
}

#[test]
fn later_layers_replace_behavior_and_narrow_ceilings_in_plane_order() {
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
            ..CeilingOverride::default()
        },
    });
    input.operation = Some(LayerOverride {
        name: "op-sync".to_owned(),
        behavior: Behavior {
            max_hops: Some(2),
            sync_scope: Some(SyncScope::Metadata),
            tier: None,
        },
        ceilings: CeilingOverride {
            max_hops: Some(3),
            ..CeilingOverride::default()
        },
    });

    let resolved = resolve(&input).expect("layered resolution succeeds");
    assert_eq!(resolved.behavior.max_hops, 2);
    assert_eq!(resolved.behavior.sync_scope, SyncScope::Metadata);
    assert_eq!(resolved.behavior.tier, Tier::Hot);
    assert_eq!(resolved.ceilings.max_hops, 3);
}

#[test]
fn layer_cannot_widen_ceiling_or_exceed_authority() {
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

    let mut unauth = base_input();
    unauth.authority_sync_scopes = vec![SyncScope::Metadata];
    // An explicit layer asking for Full exceeds Metadata-only authority
    // (mode defaults are clamped to authority; explicit layers are not).
    unauth.tenant = Some(LayerOverride {
        name: "tenant-unauth".to_owned(),
        behavior: Behavior {
            max_hops: None,
            sync_scope: Some(SyncScope::Full),
            tier: None,
        },
        ceilings: CeilingOverride::default(),
    });
    assert!(matches!(
        resolve(&unauth),
        Err(ResolveError::AuthorityExceeded { .. })
    ));
}

#[test]
fn empty_authority_or_empty_scope_name_is_rejected() {
    let mut empty_auth = base_input();
    empty_auth.authority_sync_scopes.clear();
    assert_eq!(resolve(&empty_auth), Err(ResolveError::EmptyAuthority));

    let mut empty_scope = base_input();
    empty_scope.peer = Some(LayerOverride {
        name: "   ".to_owned(),
        behavior: Behavior::default(),
        ceilings: CeilingOverride::default(),
    });
    assert_eq!(resolve(&empty_scope), Err(ResolveError::EmptyScope));
}
