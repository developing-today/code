#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeMap;

use id_caps::role_config::RoleRegistry;
use id_caps::work_surfaces::{
    BoardDefinition, CatchUp, ConflictModel, DocumentDefinition, EVENT_BOARD_DEFINE,
    EVENT_DOCUMENT_EDIT, EditOp, ItemDraft, MAX_TITLE_BYTES, Priority, ReviewState, SurfaceActor,
    SurfaceId, WorkSurfaces,
};

#[test]
fn board_definition_item_creation_and_catch_up_diffs() {
    assert_eq!(EVENT_BOARD_DEFINE, "surface.board.define");
    assert_eq!(EVENT_DOCUMENT_EDIT, "surface.document.edit");
    assert_eq!(MAX_TITLE_BYTES, 200);

    let mut surfaces = WorkSurfaces::new("lobby");
    let registry = RoleRegistry::new("lobby");
    let owner = SurfaceActor::owner("owner-1");

    let board_ver = surfaces
        .define_board(&owner, BoardDefinition::starter("sprint"), 100)
        .unwrap();
    assert_eq!(board_ver, 1);

    let item_id = surfaces
        .create_item(
            &registry,
            &owner,
            "sprint",
            ItemDraft {
                title: "Ship contract tests".to_owned(),
                description: "Cover work_surfaces lifecycle".to_owned(),
                priority: Priority::High,
                ..ItemDraft::default()
            },
            101,
        )
        .unwrap();
    assert_eq!(item_id, 1);

    let view = surfaces.board(&registry, &owner, "sprint", 102).unwrap();
    assert_eq!(view.items.len(), 1);
    assert_eq!(view.items[0].title, "Ship contract tests");

    let catch_up = surfaces
        .catch_up(
            &registry,
            &owner,
            &SurfaceId::Board("sprint".to_owned()),
            0,
            1,
        )
        .unwrap();
    match catch_up {
        CatchUp::Diffs { changes, .. } => assert!(changes.len() >= 2),
        CatchUp::Snapshot { .. } => unreachable!("retention is default 1024"),
    }
}

#[test]
fn append_only_document_edits_and_review_state_transitions() {
    let mut surfaces = WorkSurfaces::new("lobby");
    let registry = RoleRegistry::new("lobby");
    let owner = SurfaceActor::owner("owner-1");

    surfaces
        .define_document(
            &owner,
            DocumentDefinition {
                name: "spec".to_owned(),
                conflict_model: ConflictModel::AppendOnly,
                roles: BTreeMap::new(),
            },
            200,
        )
        .unwrap();

    let rev1 = surfaces
        .edit_document(
            &registry,
            &owner,
            "spec",
            EditOp::Append {
                text: "v1".to_owned(),
            },
            0,
            201,
        )
        .unwrap();
    assert_eq!(rev1, 1);

    assert!(
        surfaces
            .edit_document(
                &registry,
                &owner,
                "spec",
                EditOp::Replace {
                    text: "overwrite".to_owned()
                },
                1,
                202,
            )
            .is_err()
    );

    surfaces
        // reviewed_revision is the document revision (1 after the
        // accepted edit), not a timestamp.
        .review_document(&registry, &owner, "spec", ReviewState::Approved, 1, 204)
        .unwrap();
    let doc = surfaces.document(&registry, &owner, "spec", 204).unwrap();
    assert_eq!(doc.content, "v1");
    assert_eq!(doc.review, ReviewState::Approved);
}
