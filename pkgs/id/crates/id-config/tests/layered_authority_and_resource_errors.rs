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
            max_hops: 3,
            max_bytes: 1024,
            max_time_ms: 5000,
            max_fan_out: 4,
        },
        authority_sync_scopes: vec![SyncScope::Metadata],
    }
}

#[test]
fn empty_authority_and_authority_exceeded_reject() {
    let mut input = base_input();
    input.authority_sync_scopes.clear();
    assert_eq!(resolve(&input).unwrap_err(), ResolveError::EmptyAuthority);

    let mut input = base_input();
    input.tenant = Some(LayerOverride {
        name: "tenant:t1".to_owned(),
        behavior: Behavior {
            sync_scope: Some(SyncScope::Full),
            ..Behavior::default()
        },
        ceilings: CeilingOverride::default(),
    });
    assert_eq!(
        resolve(&input).unwrap_err(),
        ResolveError::AuthorityExceeded {
            scope: "override:tenant:t1".to_owned(),
            field: "sync_scope",
            value: SyncScope::Full,
        }
    );
}

#[test]
fn resource_exceeded_at_mode_or_intermediate_layer_is_not_masked() {
    let mut input = base_input();
    input.mode = Mode::FederatedRelay; // defaults max_hops = 5 > ceiling 3
    assert_eq!(
        resolve(&input).unwrap_err(),
        ResolveError::ResourceExceeded {
            scope: "mode:federated-relay".to_owned(),
            field: "max_hops",
            value: 5,
            ceiling: 3,
        }
    );

    // Tenant sets max_hops = 4 (above ceiling 3) even though peer later sets 1.
    let mut input = base_input();
    input.tenant = Some(LayerOverride {
        name: "tenant:over".to_owned(),
        behavior: Behavior {
            max_hops: Some(4),
            ..Behavior::default()
        },
        ceilings: CeilingOverride::default(),
    });
    input.peer = Some(LayerOverride {
        name: "peer:low".to_owned(),
        behavior: Behavior {
            max_hops: Some(1),
            ..Behavior::default()
        },
        ceilings: CeilingOverride::default(),
    });
    assert_eq!(
        resolve(&input).unwrap_err(),
        ResolveError::ResourceExceeded {
            scope: "override:tenant:over".to_owned(),
            field: "max_hops",
            value: 4,
            ceiling: 3,
        }
    );
}
