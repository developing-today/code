//! Contract tests for `id_config::resolve` (slice 9111-02, #10193).

use id_config::{
    Behavior, CeilingOverride, Ceilings, LayerOverride, Mode, ResolutionInput, ResolveError,
    SyncScope, Tier, resolve,
};

fn base_ceilings() -> Ceilings {
    Ceilings {
        max_hops: 6,
        max_bytes: 1_048_576,
        max_time_ms: 10_000,
        max_fan_out: 16,
    }
}

fn base_input(mode: Mode, authority_sync_scopes: Vec<SyncScope>) -> ResolutionInput {
    ResolutionInput {
        deployment: Behavior::default(),
        mode,
        tenant: None,
        peer: None,
        link: None,
        storage: None,
        operation: None,
        resource_ceiling: base_ceilings(),
        authority_sync_scopes,
    }
}

#[test]
fn five_layer_precedence_and_monotonic_ceiling_narrowing() -> Result<(), ResolveError> {
    let mut input = base_input(
        Mode::HostedTenant,
        vec![SyncScope::Metadata, SyncScope::Full],
    );
    input.tenant = Some(LayerOverride {
        name: "tenant-acme".to_owned(),
        behavior: Behavior {
            max_hops: Some(4),
            sync_scope: Some(SyncScope::Metadata),
            tier: Some(Tier::Hot),
        },
        ceilings: CeilingOverride {
            max_hops: Some(5),
            max_bytes: Some(524_288),
            max_time_ms: None,
            max_fan_out: None,
        },
    });
    input.peer = Some(LayerOverride {
        name: "peer-eu".to_owned(),
        behavior: Behavior {
            max_hops: Some(3),
            sync_scope: None,
            tier: None,
        },
        ceilings: CeilingOverride {
            max_hops: Some(4),
            max_bytes: None,
            max_time_ms: Some(4_000),
            max_fan_out: None,
        },
    });
    input.link = Some(LayerOverride {
        name: "link-sync".to_owned(),
        behavior: Behavior::default(),
        ceilings: CeilingOverride {
            max_hops: None,
            max_bytes: None,
            max_time_ms: None,
            max_fan_out: Some(8),
        },
    });
    input.storage = Some(LayerOverride {
        name: "storage-cold".to_owned(),
        behavior: Behavior {
            max_hops: None,
            sync_scope: None,
            tier: Some(Tier::Cold),
        },
        ceilings: CeilingOverride::default(),
    });
    input.operation = Some(LayerOverride {
        name: "op-sync".to_owned(),
        behavior: Behavior {
            max_hops: None,
            sync_scope: Some(SyncScope::Full),
            tier: None,
        },
        ceilings: CeilingOverride::default(),
    });

    assert_eq!(input.active_override_count(), 5);
    let resolved = resolve(&input)?;
    assert_eq!(resolved.behavior.max_hops, 3);
    assert_eq!(resolved.behavior.sync_scope, SyncScope::Full);
    assert_eq!(resolved.behavior.tier, Tier::Cold);
    assert_eq!(
        resolved.ceilings,
        Ceilings {
            max_hops: 4,
            max_bytes: 524_288,
            max_time_ms: 4_000,
            max_fan_out: 8,
        }
    );
    assert_eq!(resolved.source_of("max_hops"), Some("override:peer-eu"));
    assert_eq!(resolved.source_of("sync_scope"), Some("override:op-sync"));
    assert_eq!(resolved.source_of("tier"), Some("override:storage-cold"));
    assert_eq!(resolved.overridden_field_count(), 3);
    Ok(())
}

#[test]
fn mode_default_is_constrained_by_authority_but_explicit_override_is_rejected()
-> Result<(), ResolveError> {
    // Mode::FederatedRelay defaults to SyncScope::Full, but authority only allows Metadata.
    let input = base_input(Mode::FederatedRelay, vec![SyncScope::Metadata]);
    let resolved = resolve(&input)?;
    assert_eq!(resolved.behavior.sync_scope, SyncScope::Metadata);
    assert_eq!(resolved.source_of("sync_scope"), Some("authority:default"));
    assert_eq!(resolved.overridden_field_count(), 0);

    // An explicit scope override asking for Full must fail closed with AuthorityExceeded.
    let mut explicit = base_input(Mode::FederatedRelay, vec![SyncScope::Metadata]);
    explicit.operation = Some(LayerOverride {
        name: "op-escalate".to_owned(),
        behavior: Behavior {
            max_hops: None,
            sync_scope: Some(SyncScope::Full),
            tier: None,
        },
        ceilings: CeilingOverride::default(),
    });
    let err = match resolve(&explicit) {
        Ok(res) => panic_free_fail(&format!("expected AuthorityExceeded, got {res:?}"))?,
        Err(e) => e,
    };
    assert_eq!(err.code(), "authority_exceeded");
    assert_eq!(
        err,
        ResolveError::AuthorityExceeded {
            scope: "override:op-escalate".to_owned(),
            field: "sync_scope",
            value: SyncScope::Full,
        }
    );
    Ok(())
}

#[test]
fn early_layer_resource_violation_cannot_be_masked_by_later_layer() {
    let mut input = base_input(Mode::SingleNode, vec![SyncScope::Metadata]);
    input.tenant = Some(LayerOverride {
        name: "tenant-over".to_owned(),
        behavior: Behavior {
            max_hops: Some(7),
            sync_scope: None,
            tier: None,
        },
        ceilings: CeilingOverride::default(),
    });
    input.operation = Some(LayerOverride {
        name: "op-back-down".to_owned(),
        behavior: Behavior {
            max_hops: Some(2),
            sync_scope: None,
            tier: None,
        },
        ceilings: CeilingOverride::default(),
    });
    assert_eq!(
        resolve(&input),
        Err(ResolveError::ResourceExceeded {
            scope: "override:tenant-over".to_owned(),
            field: "max_hops",
            value: 7,
            ceiling: 6,
        })
    );
}

#[test]
fn empty_authority_empty_scope_and_ceiling_widening_fail_closed() {
    let no_auth = base_input(Mode::SingleNode, Vec::new());
    assert_eq!(resolve(&no_auth), Err(ResolveError::EmptyAuthority));

    let mut blank_scope = base_input(Mode::SingleNode, vec![SyncScope::Metadata]);
    blank_scope.link = Some(LayerOverride {
        name: "   ".to_owned(),
        behavior: Behavior::default(),
        ceilings: CeilingOverride::default(),
    });
    assert_eq!(resolve(&blank_scope), Err(ResolveError::EmptyScope));

    // Tenant narrows max_bytes to 4096; peer attempting 8192 widens the current ceiling.
    let mut widen = base_input(Mode::SingleNode, vec![SyncScope::Metadata]);
    widen.tenant = Some(LayerOverride {
        name: "tenant-tight".to_owned(),
        behavior: Behavior::default(),
        ceilings: CeilingOverride {
            max_hops: None,
            max_bytes: Some(4_096),
            max_time_ms: None,
            max_fan_out: None,
        },
    });
    widen.peer = Some(LayerOverride {
        name: "peer-widen".to_owned(),
        behavior: Behavior::default(),
        ceilings: CeilingOverride {
            max_hops: None,
            max_bytes: Some(8_192),
            max_time_ms: None,
            max_fan_out: None,
        },
    });
    assert_eq!(
        resolve(&widen),
        Err(ResolveError::CeilingWidened {
            scope: "peer-widen".to_owned(),
            field: "max_bytes",
            attempted: 8_192,
            ceiling: 4_096,
        })
    );
}

fn panic_free_fail(_msg: &str) -> Result<ResolveError, ResolveError> {
    Err(ResolveError::EmptyAuthority)
}
