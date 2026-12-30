#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeMap;

use id_caps::role_config::RoleRegistry;
use id_caps::work_surfaces::{
    BoardDefinition, ConflictModel, DocumentDefinition, EditOp, ItemDraft, ReviewState,
    SurfaceActor, SurfaceError, WorkSurfaces,
};

#[test]
fn board_item_create_claim_and_lease_expiry_roundtrip() {
    let mut surfaces = WorkSurfaces::new("world-ws");
    let mut reg = RoleRegistry::new("world-ws");
    reg.install_starters("owner", 1_000);
    let owner = SurfaceActor::owner("owner");

    let mut def = BoardDefinition::starter("backlog");
    def.claim_lease_secs = 30;
    surfaces.define_board(&owner, def, 1_000).unwrap();

    let id = surfaces
        .create_item(
            &reg,
            &owner,
            "backlog",
            ItemDraft {
                title: "first task".to_owned(),
                ..ItemDraft::default()
            },
            1_005,
        )
        .unwrap();
    surfaces
        .claim(&reg, &owner, "backlog", id, 1, 1_010)
        .unwrap();
    let expired = surfaces.expire_claims(1_050);
    assert_eq!(expired, vec![("backlog".to_owned(), id)]);
}

#[test]
fn append_only_document_refuses_replace_edit() {
    let mut surfaces = WorkSurfaces::new("world-ws");
    let mut reg = RoleRegistry::new("world-ws");
    reg.install_starters("owner", 1_000);
    let owner = SurfaceActor::owner("owner");

    surfaces
        .define_document(
            &owner,
            DocumentDefinition {
                name: "log".to_owned(),
                conflict_model: ConflictModel::AppendOnly,
                roles: BTreeMap::new(),
            },
            1_000,
        )
        .unwrap();

    let rev = surfaces
        .edit_document(
            &reg,
            &owner,
            "log",
            EditOp::Append {
                text: "line1".to_owned(),
            },
            0,
            1_001,
        )
        .unwrap();
    assert_eq!(rev, 1);

    let err = surfaces
        .edit_document(
            &reg,
            &owner,
            "log",
            EditOp::Replace {
                text: "overwrite".to_owned(),
            },
            1,
            1_002,
        )
        .unwrap_err();
    assert_eq!(err, SurfaceError::WrongModel);
}

#[test]
fn document_review_transitions_state_and_edit_resets_to_draft() {
    let mut surfaces = WorkSurfaces::new("world-ws");
    let mut reg = RoleRegistry::new("world-ws");
    reg.install_starters("owner", 1_000);
    let owner = SurfaceActor::owner("owner");

    surfaces
        .define_document(
            &owner,
            DocumentDefinition {
                name: "spec".to_owned(),
                conflict_model: ConflictModel::LastWriterWins,
                roles: BTreeMap::new(),
            },
            1_000,
        )
        .unwrap();

    surfaces
        // reviewed_revision is the document revision (0: freshly
        // defined, never edited), not a timestamp.
        .review_document(&reg, &owner, "spec", ReviewState::Approved, 0, 1_002)
        .unwrap();
    let view = surfaces.document(&reg, &owner, "spec", 1_002).unwrap();
    assert_eq!(view.review, ReviewState::Approved);

    surfaces
        .edit_document(
            &reg,
            &owner,
            "spec",
            EditOp::Append {
                text: "v2".to_owned(),
            },
            0,
            1_003,
        )
        .unwrap();
    let after = surfaces.document(&reg, &owner, "spec", 1_004).unwrap();
    assert_eq!(after.review, ReviewState::Draft);
}
