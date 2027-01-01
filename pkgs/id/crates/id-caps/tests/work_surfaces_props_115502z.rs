//! Property-based integration tests for `id_caps::work_surfaces`.
//!
//! Run tag: `115502z` (`Gemini`, `2027-01-01T11:55:02Z` / `2027-01-01T05:55:02-06:00`).

use id_caps::work_surfaces::{
    BoardDefinition, BoardPermissions, ConflictModel, DocumentDefinition, ItemDraft, Priority,
    SurfaceActor, SurfaceError, WorkSurfaces,
};
use proptest::prelude::*;
use std::collections::BTreeMap;

fn valid_name() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9_-]{0,23}".prop_map(String::from)
}

fn any_priority() -> impl Strategy<Value = Priority> {
    prop_oneof![
        Just(Priority::Low),
        Just(Priority::Normal),
        Just(Priority::High),
        Just(Priority::Urgent),
    ]
}

fn any_conflict_model() -> impl Strategy<Value = ConflictModel> {
    prop_oneof![
        Just(ConflictModel::AppendOnly),
        Just(ConflictModel::LastWriteWins),
    ]
}

fn board_permissions() -> impl Strategy<Value = BoardPermissions> {
    (any::<bool>(), any::<bool>(), any::<bool>(), any::<bool>(), any::<bool>()).prop_map(
        |(read, create, claim, move_items, close)| BoardPermissions {
            read,
            create,
            claim,
            move_items,
            close,
        },
    )
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(128))]

    #[test]
    fn starter_board_definition_roundtrips_serde_json(name in valid_name()) {
        let def = BoardDefinition::starter(&name);
        let json = serde_json::to_string(&def)
            .map_err(|e| TestCaseError::fail(format!("serialize failed: {e}")))?;
        let decoded: BoardDefinition = serde_json::from_str(&json)
            .map_err(|e| TestCaseError::fail(format!("deserialize failed: {e}")))?;
        prop_assert_eq!(decoded, def);
    }

    #[test]
    fn board_permissions_roundtrips_serde_json(perms in board_permissions()) {
        let json = serde_json::to_string(&perms)
            .map_err(|e| TestCaseError::fail(format!("serialize failed: {e}")))?;
        let decoded: BoardPermissions = serde_json::from_str(&json)
            .map_err(|e| TestCaseError::fail(format!("deserialize failed: {e}")))?;
        prop_assert_eq!(decoded, perms);
    }

    #[test]
    fn item_draft_roundtrips_serde_json(
        title in "[a-zA-Z0-9 _-]{1,40}",
        description in "[a-zA-Z0-9 _-]{0,60}",
        priority in any_priority(),
    ) {
        let draft = ItemDraft {
            title,
            description,
            priority,
            blocked_by: Default::default(),
            artifacts: Vec::new(),
        };
        let json = serde_json::to_string(&draft)
            .map_err(|e| TestCaseError::fail(format!("serialize failed: {e}")))?;
        let decoded: ItemDraft = serde_json::from_str(&json)
            .map_err(|e| TestCaseError::fail(format!("deserialize failed: {e}")))?;
        prop_assert_eq!(decoded, draft);
    }

    #[test]
    fn owner_can_define_and_redefine_starter_board_monotonic_version(
        world in valid_name(),
        board in valid_name(),
        owner_label in valid_name(),
        t1 in 1u64..10_000u64,
        dt in 0u64..10_000u64,
    ) {
        let mut surfaces = WorkSurfaces::new(world.clone());
        let owner = SurfaceActor::owner(&owner_label);
        let def1 = BoardDefinition::starter(&board);
        let v1 = surfaces.define_board(&owner, def1.clone(), t1)
            .map_err(|e| TestCaseError::fail(format!("first define failed: {e:?}")))?;
        let rev1 = surfaces.revision();
        let v2 = surfaces.define_board(&owner, def1, t1.saturating_add(dt))
            .map_err(|e| TestCaseError::fail(format!("second define failed: {e:?}")))?;
        let rev2 = surfaces.revision();
        prop_assert_eq!(surfaces.world(), world.as_str());
        prop_assert_eq!(v1, 1);
        prop_assert_eq!(v2, 2);
        prop_assert!(rev2 > rev1);
        prop_assert!(surfaces.events().len() >= 2);
    }

    #[test]
    fn non_owner_cannot_define_board_or_document(
        world in valid_name(),
        name in valid_name(),
        conflict_model in any_conflict_model(),
        now in 0u64..10_000u64,
    ) {
        let mut surfaces = WorkSurfaces::new(world);
        let board_res = surfaces.define_board(&SurfaceActor::Host, BoardDefinition::starter(&name), now);
        prop_assert!(matches!(board_res, Err(SurfaceError::NotOwner)));
        let doc_def = DocumentDefinition {
            name,
            conflict_model,
            roles: BTreeMap::new(),
        };
        let doc_res = surfaces.define_document(&SurfaceActor::Host, doc_def, now);
        prop_assert!(matches!(doc_res, Err(SurfaceError::NotOwner)));
        prop_assert_eq!(surfaces.revision(), 0);
    }

    #[test]
    fn define_document_succeeds_for_owner_and_preserves_world(
        world in valid_name(),
        name in valid_name(),
        owner_label in valid_name(),
        conflict_model in any_conflict_model(),
        now in 1u64..10_000u64,
    ) {
        let mut surfaces = WorkSurfaces::with_retention(world.clone(), 64);
        let owner = SurfaceActor::owner(&owner_label);
        let def = DocumentDefinition {
            name,
            conflict_model,
            roles: BTreeMap::new(),
        };
        let ver = surfaces.define_document(&owner, def, now)
            .map_err(|e| TestCaseError::fail(format!("define_document failed: {e:?}")))?;
        prop_assert_eq!(surfaces.world(), world.as_str());
        prop_assert_eq!(ver, 1);
        prop_assert!(surfaces.revision() >= 1);
    }

    #[test]
    fn surface_error_codes_are_non_empty_for_not_owner(
        world in valid_name(),
        name in valid_name(),
    ) {
        let mut surfaces = WorkSurfaces::new(world);
        if let Err(err) = surfaces.define_board(&SurfaceActor::Host, BoardDefinition::starter(&name), 1) {
            prop_assert!(!err.code().is_empty());
        } else {
            return Err(TestCaseError::fail("expected host define_board to fail"));
        }
    }
}
