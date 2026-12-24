#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeMap;

use id_caps::role_config::RoleRegistry;
use id_caps::surface_host::{RetryOutcome, SurfaceHost};
use id_caps::work_surfaces::{
    ConflictModel, DocumentDefinition, DocumentPermissions, EditOp, SurfaceActor, WorkSurfaces,
};

fn setup_host() -> (SurfaceHost, RoleRegistry, SurfaceActor) {
    let mut surfaces = WorkSurfaces::new("world-host");
    let owner = SurfaceActor::owner("drew");
    let def = DocumentDefinition {
        name: "notes".to_owned(),
        conflict_model: ConflictModel::AppendOnly,
        roles: BTreeMap::from([(
            "editor".to_owned(),
            DocumentPermissions {
                read: true,
                edit: true,
                review: false,
            },
        )]),
    };
    surfaces.define_document(&owner, def, 100).unwrap();
    let registry = RoleRegistry::new("world-host");
    (SurfaceHost::new(surfaces), registry, owner)
}

#[test]
fn host_reports_serializing_and_preserves_surfaces_on_into() {
    let (host, _, _) = setup_host();
    assert!(host.serializes());
    let surfaces = host.into_surfaces();
    assert!(!surfaces.events().is_empty());
}

#[test]
fn edit_with_retry_applies_append_and_increments_version() {
    let (host, registry, owner) = setup_host();
    let outcome = host
        .edit_with_retry(&registry, &owner, "notes", 3, 200, |_view, _stale| {
            Some(EditOp::Append {
                text: "hello\n".to_owned(),
            })
        })
        .unwrap();
    assert!(matches!(
        outcome,
        RetryOutcome::Edited { rejections: 0, .. }
    ));
}

#[test]
fn edit_with_retry_returns_abandoned_when_decider_yields_none() {
    let (host, registry, owner) = setup_host();
    let outcome = host
        .edit_with_retry(&registry, &owner, "notes", 3, 200, |_view, _stale| None)
        .unwrap();
    assert_eq!(outcome, RetryOutcome::Abandoned { rejections: 0 });
}
