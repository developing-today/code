#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeMap;

use id_caps::role_config::RoleRegistry;
use id_caps::surface_host::{EVENT_HOST_REFUSED, RetryOutcome, SurfaceHost};
use id_caps::work_surfaces::{
    ConflictModel, DocumentDefinition, EditOp, SurfaceActor, SurfaceId, WorkSurfaces,
};

#[test]
fn surface_host_serializes_document_definition_and_retry_edits() {
    assert_eq!(EVENT_HOST_REFUSED, "surface.host.refused");

    let host = SurfaceHost::new(WorkSurfaces::new("lobby"));
    assert!(host.serializes());

    let owner = SurfaceActor::owner("owner-1");
    let registry = RoleRegistry::new("lobby");
    let doc_id = SurfaceId::Document("notes".to_owned());

    let def = DocumentDefinition {
        name: "notes".to_owned(),
        conflict_model: ConflictModel::AppendOnly,
        roles: BTreeMap::new(),
    };
    let version = host
        .write(&owner, &doc_id, 100, |s| {
            s.define_document(&owner, def, 100)
        })
        .unwrap();
    assert_eq!(version, 1);

    let outcome = host
        .edit_with_retry(&registry, &owner, "notes", 3, 101, |_view, _stale| {
            Some(EditOp::Append {
                text: "hello
"
                .to_owned(),
            })
        })
        .unwrap();
    assert_eq!(
        outcome,
        RetryOutcome::Edited {
            revision: 1,
            rejections: 0
        }
    );

    let abandoned = host
        .edit_with_retry(&registry, &owner, "notes", 3, 102, |_view, _stale| None)
        .unwrap();
    assert_eq!(abandoned, RetryOutcome::Abandoned { rejections: 0 });

    let surfaces = host.into_surfaces();
    assert_eq!(surfaces.world(), "lobby");
    assert!(surfaces.revision() >= 2);
}
