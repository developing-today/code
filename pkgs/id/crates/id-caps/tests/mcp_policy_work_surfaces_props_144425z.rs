//! Property-based tests for `mcp_policy` `CeilingLeg` display/parse roundtrips
//! and `work_surfaces` board/document definition and revision monotonicity (run `144425z`).
//!
//! Refs #4403, #25105.

use std::collections::BTreeMap;

use id_caps::mcp_policy::{CeilingLeg, QUOTA_PARK_EVENT, Quota};
use id_caps::work_surfaces::{
    BoardDefinition, ConflictModel, DEFAULT_RETAINED_CHANGES, DocumentDefinition,
    DocumentPermissions, MAX_DESCRIPTION_BYTES, MAX_DOCUMENT_BYTES, MAX_TITLE_BYTES, SurfaceActor,
    SurfaceError, WorkSurfaces,
};
use proptest::prelude::*;

proptest! {
    #[test]
    fn ceiling_leg_display_and_from_detail_roundtrip(
        name in "[a-z][a-z0-9._-]{0,24}",
        variant in 0u8..6,
    ) {
        let leg = match variant {
            0 => CeilingLeg::Tool(name),
            1 => CeilingLeg::World(name),
            2 => CeilingLeg::ObjectClass(name),
            3 => CeilingLeg::ClassNotEstablished,
            4 => CeilingLeg::Program(name),
            _ => CeilingLeg::NoProgram,
        };
        let rendered = leg.to_string();
        let parsed = CeilingLeg::from_detail(&rendered);
        prop_assert_eq!(parsed, Some(leg));
    }

    #[test]
    fn ceiling_leg_from_detail_rejects_unrelated_strings(
        noise in "[a-z0-9 _-]{0,32}",
    ) {
        prop_assume!(!noise.contains("outside the capability ceiling"));
        prop_assume!(!noise.contains("outside the program-invoke allowlist"));
        prop_assume!(noise != "the object class of the inspect target is not established");
        prop_assume!(noise != "program.invoke names no program");
        prop_assert_eq!(CeilingLeg::from_detail(&noise), None);
    }

    #[test]
    fn work_surfaces_owner_board_and_doc_definitions_advance_revision_monotonically(
        world in "[a-z][a-z0-9-]{1,12}",
        board_name in "[a-z][a-z0-9-]{1,12}",
        doc_name in "[a-z][a-z0-9-]{1,12}",
        t0 in 1_000u64..10_000_000,
    ) {
        let mut surfaces = WorkSurfaces::new(world.clone());
        prop_assert_eq!(surfaces.world(), world.as_str());
        prop_assert_eq!(surfaces.revision(), 0);

        let owner = SurfaceActor::owner("owner");
        let b_res = surfaces.define_board(&owner, BoardDefinition::starter(&board_name), t0);
        prop_assert!(b_res.is_ok());
        let rev_after_board = surfaces.revision();
        prop_assert!(rev_after_board >= 1);

        let doc_def = DocumentDefinition {
            name: doc_name.clone(),
            conflict_model: ConflictModel::LastWriterWins,
            roles: BTreeMap::from([(
                "participant".to_owned(),
                DocumentPermissions {
                    read: true,
                    edit: true,
                    review: false,
                },
            )]),
        };
        let d_res = surfaces.define_document(&owner, doc_def, t0.saturating_add(1));
        prop_assert!(d_res.is_ok());
        prop_assert!(surfaces.revision() > rev_after_board);
        prop_assert_eq!(surfaces.events().len(), 2);
    }

    #[test]
    fn work_surfaces_non_owner_cannot_define_board(
        role in "[a-z][a-z0-9-]{1,12}",
        board_name in "[a-z][a-z0-9-]{1,12}",
    ) {
        let mut surfaces = WorkSurfaces::new("studio");
        let non_owner = SurfaceActor::Agent {
            agent: "01".repeat(32),
            role,
        };
        let res = surfaces.define_board(&non_owner, BoardDefinition::starter(&board_name), 1_000);
        prop_assert!(matches!(res, Err(SurfaceError::Denied { .. })));
        prop_assert_eq!(surfaces.revision(), 0);
    }
}

#[test]
fn policy_and_surface_constants_are_sane() {
    assert!(!QUOTA_PARK_EVENT.is_empty());
    let z = Quota::zero();
    assert_eq!(z, Quota::zero());
    assert!(MAX_TITLE_BYTES > 0);
    assert!(MAX_DESCRIPTION_BYTES > MAX_TITLE_BYTES);
    assert!(MAX_DOCUMENT_BYTES > MAX_DESCRIPTION_BYTES);
    assert!(DEFAULT_RETAINED_CHANGES > 0);
}
