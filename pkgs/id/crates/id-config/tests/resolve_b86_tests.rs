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
            max_bytes: 1_000_000,
            max_time_ms: 10_000,
            max_fan_out: 16,
        },
        authority_sync_scopes: vec![SyncScope::Metadata, SyncScope::Full],
    }
}

#[test]
fn resolve_applies_layer_overrides_and_records_provenance() {
    let mut input = base_input();
    input.tenant = Some(LayerOverride {
        name: "tenant:acme".to_owned(),
        behavior: Behavior {
            max_hops: Some(2),
            sync_scope: Some(SyncScope::Metadata),
            tier: Some(Tier::Cold),
        },
        ceilings: CeilingOverride {
            max_hops: Some(3),
            ..CeilingOverride::default()
        },
    });

    let resolved = resolve(&input).expect("layer resolution succeeds");
    assert_eq!(resolved.behavior.max_hops, 2);
    assert_eq!(resolved.behavior.sync_scope, SyncScope::Metadata);
    assert_eq!(resolved.behavior.tier, Tier::Cold);
    assert_eq!(resolved.ceilings.max_hops, 3);
    assert!(resolved.provenance.contains_key("max_hops"));
}

#[test]
fn resolve_rejects_empty_authority_and_authority_exceeded() {
    let mut empty_auth = base_input();
    empty_auth.authority_sync_scopes.clear();
    assert!(matches!(
        resolve(&empty_auth),
        Err(ResolveError::EmptyAuthority)
    ));

    let mut narrow_auth = base_input();
    narrow_auth.authority_sync_scopes = vec![SyncScope::Metadata];
    // An explicit layer asking for Full exceeds Metadata-only authority
    // (mode defaults are clamped to authority; explicit layers are not).
    narrow_auth.tenant = Some(LayerOverride {
        name: "tenant:full".to_owned(),
        behavior: Behavior {
            max_hops: None,
            sync_scope: Some(SyncScope::Full),
            tier: None,
        },
        ceilings: CeilingOverride::default(),
    });
    assert!(matches!(
        resolve(&narrow_auth),
        Err(ResolveError::AuthorityExceeded { .. })
    ));
}

#[test]
fn resolve_rejects_ceiling_widening_and_resource_exceeded() {
    let mut widen = base_input();
    widen.tenant = Some(LayerOverride {
        name: "tenant:wide".to_owned(),
        behavior: Behavior::default(),
        ceilings: CeilingOverride {
            max_hops: Some(8),
            ..CeilingOverride::default()
        },
    });
    assert!(matches!(
        resolve(&widen),
        Err(ResolveError::CeilingWidened { .. })
    ));

    let mut over_hops = base_input();
    over_hops.resource_ceiling.max_hops = 2;
    // HostedTenant defaults to max_hops = 3 > 2
    assert!(matches!(
        resolve(&over_hops),
        Err(ResolveError::ResourceExceeded { .. })
    ));
}
