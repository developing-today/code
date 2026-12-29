#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeMap;

use id_caps::role_config::RoleRegistry;
use id_caps::surface_host::{RetryOutcome, SurfaceHost};
use id_caps::work_surfaces::{
    ConflictModel, DocumentDefinition, DocumentPermissions, EditOp, SurfaceActor, SurfaceId,
    WorkSurfaces,
};

fn setup_host() -> (SurfaceHost, RoleRegistry) {
    let mut surfaces = WorkSurfaces::new("world-host");
    let mut reg = RoleRegistry::new("world-host");
    reg.install_starters("owner", 1_000);
    let owner = SurfaceActor::owner("owner");
    let mut roles = BTreeMap::new();
    roles.insert(
        "participant".to_owned(),
        DocumentPermissions {
            read: true,
            edit: true,
            review: false,
        },
    );
    surfaces
        .define_document(
            &owner,
            DocumentDefinition {
                name: "notes".to_owned(),
                conflict_model: ConflictModel::AppendOnly,
                roles,
            },
            1_000,
        )
        .unwrap();
    (SurfaceHost::new(surfaces), reg)
}

#[test]
fn surface_host_serializes_reads_and_writes() {
    let (host, reg) = setup_host();
    assert!(host.serializes());
    let owner = SurfaceActor::owner("owner");
    let view = host
        .read(|s| s.document(&reg, &owner, "notes", 1_001))
        .unwrap();
    assert_eq!(view.revision, 0);
    assert!(view.content.is_empty());
}

#[test]
fn edit_with_retry_lands_append_edit_on_first_attempt() {
    let (host, reg) = setup_host();
    let owner = SurfaceActor::owner("owner");
    let outcome = host
        .edit_with_retry(&reg, &owner, "notes", 3, 1_002, |_view, _stale| {
            Some(EditOp::Append {
                text: "hello".to_owned(),
            })
        })
        .unwrap();
    assert_eq!(
        outcome,
        RetryOutcome::Edited {
            revision: 1,
            rejections: 0,
        }
    );
}

#[test]
fn edit_with_retry_returns_abandoned_when_callback_returns_none() {
    let (host, reg) = setup_host();
    let owner = SurfaceActor::owner("owner");
    let outcome = host
        .edit_with_retry(&reg, &owner, "notes", 3, 1_003, |_view, _stale| None)
        .unwrap();
    assert_eq!(outcome, RetryOutcome::Abandoned { rejections: 0 });
    let surfaces = host.into_surfaces();
    assert_eq!(surfaces.world(), "world-host");
    assert_eq!(
        SurfaceId::Document("notes".to_owned()),
        SurfaceId::Document("notes".to_owned())
    );
}
