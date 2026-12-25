#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_config::{
    Behavior, CeilingOverride, Ceilings, LayerOverride, Mode, ResolutionInput, ResolveError,
    SyncScope, resolve,
};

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
            max_bytes: 10_000,
            max_time_ms: 30_000,
            max_fan_out: 16,
        },
        authority_sync_scopes: vec![SyncScope::Metadata, SyncScope::Full],
    }
}

#[test]
fn ceilings_narrow_monotonically_across_layers() {
    let mut input = base_input();
    input.tenant = Some(LayerOverride {
        name: "tenant:t1".to_owned(),
        behavior: Behavior::default(),
        ceilings: CeilingOverride {
            max_hops: Some(6),
            max_bytes: Some(8_000),
            max_time_ms: Some(20_000),
            max_fan_out: Some(12),
        },
    });
    input.peer = Some(LayerOverride {
        name: "peer:p1".to_owned(),
        behavior: Behavior::default(),
        ceilings: CeilingOverride {
            max_hops: Some(4),
            max_bytes: None,
            max_time_ms: Some(10_000),
            max_fan_out: None,
        },
    });
    input.operation = Some(LayerOverride {
        name: "op:sync".to_owned(),
        behavior: Behavior::default(),
        ceilings: CeilingOverride {
            max_hops: Some(2),
            max_bytes: Some(4_096),
            max_time_ms: None,
            max_fan_out: Some(4),
        },
    });

    let out = resolve(&input).unwrap();
    assert_eq!(out.ceilings.max_hops, 2);
    assert_eq!(out.ceilings.max_bytes, 4_096);
    assert_eq!(out.ceilings.max_time_ms, 10_000);
    assert_eq!(out.ceilings.max_fan_out, 4);
}

#[test]
fn widening_already_narrowed_ceiling_or_empty_scope_rejects() {
    let mut input = base_input();
    input.tenant = Some(LayerOverride {
        name: "tenant:t1".to_owned(),
        behavior: Behavior::default(),
        ceilings: CeilingOverride {
            max_bytes: Some(2_048),
            ..CeilingOverride::default()
        },
    });
    input.peer = Some(LayerOverride {
        name: "peer:p1".to_owned(),
        behavior: Behavior::default(),
        ceilings: CeilingOverride {
            max_bytes: Some(4_096),
            ..CeilingOverride::default()
        },
    });
    assert_eq!(
        resolve(&input).unwrap_err(),
        ResolveError::CeilingWidened {
            scope: "peer:p1".to_owned(),
            field: "max_bytes",
            attempted: 4_096,
            ceiling: 2_048,
        }
    );

    let mut input = base_input();
    input.link = Some(LayerOverride {
        name: "  ".to_owned(),
        behavior: Behavior::default(),
        ceilings: CeilingOverride::default(),
    });
    assert_eq!(resolve(&input).unwrap_err(), ResolveError::EmptyScope);
}
