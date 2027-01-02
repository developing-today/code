//! Integration contract tests for `id_config::resolve` (Refs #10193).
//!
//! Covers fixed layer precedence, provenance attribution, authority default
//! constraining, monotonic ceiling narrowing, and stable error codes.

use id_config::{
    Behavior, CeilingOverride, Ceilings, LayerOverride, Mode, ResolutionInput, ResolveError,
    SyncScope, Tier, resolve,
};

fn base_ceilings() -> Ceilings {
    Ceilings {
        max_hops: 5,
        max_bytes: 1_024 * 1_024,
        max_time_ms: 10_000,
        max_fan_out: 8,
    }
}

fn base_input() -> ResolutionInput {
    ResolutionInput {
        deployment: Behavior::default(),
        mode: Mode::HostedTenant,
        tenant: None,
        peer: None,
        link: None,
        storage: None,
        operation: None,
        resource_ceiling: base_ceilings(),
        authority_sync_scopes: vec![SyncScope::Metadata, SyncScope::Full],
    }
}

#[test]
fn resolve_rejects_empty_authority_with_stable_code() {
    let mut input = base_input();
    input.authority_sync_scopes.clear();
    let err = resolve(&input);
    assert_eq!(err, Err(ResolveError::EmptyAuthority));
    if let Err(reason) = err {
        assert_eq!(reason.code(), "empty_authority");
    }
}

#[test]
fn resolve_constrains_mode_default_when_authority_excludes_full() {
    let mut input = base_input();
    input.mode = Mode::HostedTenant;
    input.authority_sync_scopes = vec![SyncScope::Metadata];

    let resolved = resolve(&input);
    assert!(resolved.is_ok());
    if let Ok(layers) = resolved {
        assert_eq!(layers.behavior.sync_scope, SyncScope::Metadata);
        assert_eq!(layers.source_of("sync_scope"), Some("authority:default"));
        assert_eq!(layers.source_of("max_hops"), Some("mode:hosted-tenant"));
        assert_eq!(layers.overridden_field_count(), 0);
    }
}

#[test]
fn resolve_applies_layers_in_fixed_precedence_and_narrows_ceilings() {
    let mut input = base_input();
    input.mode = Mode::SingleNode;
    input.tenant = Some(LayerOverride {
        name: "tenant-alpha".to_owned(),
        behavior: Behavior {
            max_hops: Some(4),
            sync_scope: Some(SyncScope::Full),
            tier: Some(Tier::Warm),
        },
        ceilings: CeilingOverride {
            max_hops: Some(4),
            max_bytes: Some(512 * 1_024),
            max_time_ms: None,
            max_fan_out: Some(6),
        },
    });
    input.peer = Some(LayerOverride {
        name: "peer-bravo".to_owned(),
        behavior: Behavior {
            max_hops: Some(3),
            sync_scope: None,
            tier: None,
        },
        ceilings: CeilingOverride {
            max_hops: Some(3),
            max_bytes: None,
            max_time_ms: Some(4_000),
            max_fan_out: None,
        },
    });
    input.link = Some(LayerOverride {
        name: "link-sync".to_owned(),
        behavior: Behavior {
            max_hops: None,
            sync_scope: Some(SyncScope::Metadata),
            tier: None,
        },
        ceilings: CeilingOverride::default(),
    });
    input.storage = Some(LayerOverride {
        name: "storage-hot".to_owned(),
        behavior: Behavior {
            max_hops: None,
            sync_scope: None,
            tier: Some(Tier::Hot),
        },
        ceilings: CeilingOverride::default(),
    });
    input.operation = Some(LayerOverride {
        name: "op-ingest".to_owned(),
        behavior: Behavior {
            max_hops: Some(2),
            sync_scope: None,
            tier: None,
        },
        ceilings: CeilingOverride {
            max_hops: Some(2),
            max_bytes: Some(256 * 1_024),
            max_time_ms: None,
            max_fan_out: None,
        },
    });

    assert_eq!(input.active_override_count(), 5);
    let resolved = resolve(&input);
    assert!(resolved.is_ok());
    if let Ok(layers) = resolved {
        assert_eq!(layers.behavior.max_hops, 2);
        assert_eq!(layers.behavior.sync_scope, SyncScope::Metadata);
        assert_eq!(layers.behavior.tier, Tier::Hot);
        assert_eq!(layers.source_of("max_hops"), Some("override:op-ingest"));
        assert_eq!(layers.source_of("sync_scope"), Some("override:link-sync"));
        assert_eq!(layers.source_of("tier"), Some("override:storage-hot"));
        assert_eq!(layers.overridden_field_count(), 3);
        assert_eq!(layers.ceilings.max_hops, 2);
        assert_eq!(layers.ceilings.max_bytes, 256 * 1_024);
        assert_eq!(layers.ceilings.max_time_ms, 4_000);
        assert_eq!(layers.ceilings.max_fan_out, 6);
    }
}

#[test]
fn resolve_rejects_empty_scope_and_widened_ceiling() {
    let mut empty_scope = base_input();
    empty_scope.tenant = Some(LayerOverride {
        name: "   ".to_owned(),
        behavior: Behavior::default(),
        ceilings: CeilingOverride::default(),
    });
    let err = resolve(&empty_scope);
    assert_eq!(err, Err(ResolveError::EmptyScope));
    if let Err(reason) = err {
        assert_eq!(reason.code(), "empty_scope");
    }

    let mut widened = base_input();
    widened.tenant = Some(LayerOverride {
        name: "tenant-narrow".to_owned(),
        behavior: Behavior::default(),
        ceilings: CeilingOverride {
            max_hops: Some(3),
            max_bytes: None,
            max_time_ms: None,
            max_fan_out: None,
        },
    });
    widened.peer = Some(LayerOverride {
        name: "peer-widen".to_owned(),
        behavior: Behavior::default(),
        ceilings: CeilingOverride {
            max_hops: Some(4),
            max_bytes: None,
            max_time_ms: None,
            max_fan_out: None,
        },
    });
    let err = resolve(&widened);
    assert!(matches!(
        err,
        Err(ResolveError::CeilingWidened {
            field: "max_hops",
            attempted: 4,
            ceiling: 3,
            ..
        })
    ));
    if let Err(reason) = err {
        assert_eq!(reason.code(), "ceiling_widened");
    }
}

#[test]
fn resolve_rejects_resource_exceeded_and_authority_exceeded() {
    let mut over_ceiling = base_input();
    over_ceiling.tenant = Some(LayerOverride {
        name: "tenant-loud".to_owned(),
        behavior: Behavior {
            max_hops: Some(6),
            sync_scope: None,
            tier: None,
        },
        ceilings: CeilingOverride::default(),
    });
    let err = resolve(&over_ceiling);
    assert!(matches!(
        err,
        Err(ResolveError::ResourceExceeded {
            field: "max_hops",
            value: 6,
            ceiling: 5,
            ..
        })
    ));
    if let Err(reason) = err {
        assert_eq!(reason.code(), "resource_exceeded");
    }

    let mut unauthorized = base_input();
    unauthorized.authority_sync_scopes = vec![SyncScope::Metadata];
    unauthorized.peer = Some(LayerOverride {
        name: "peer-full".to_owned(),
        behavior: Behavior {
            max_hops: None,
            sync_scope: Some(SyncScope::Full),
            tier: None,
        },
        ceilings: CeilingOverride::default(),
    });
    let err = resolve(&unauthorized);
    assert!(matches!(
        err,
        Err(ResolveError::AuthorityExceeded {
            field: "sync_scope",
            value: SyncScope::Full,
            ..
        })
    ));
    if let Err(reason) = err {
        assert_eq!(reason.code(), "authority_exceeded");
    }
}
