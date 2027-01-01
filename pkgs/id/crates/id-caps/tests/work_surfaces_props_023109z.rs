//! Property-based tests for `id_caps::work_surfaces` invariants.
//!
//! Covers board and document definition validation, serde round-trips,
//! capability-gated reads/writes, claim contention and lease expiry, stale
//! version/revision refusals, document conflict models (`AppendOnly` vs
//! `LastWriterWins`), historical reconstruction (`document_at`), review reset
//! on edit, and `catch_up` diff vs snapshot fallback.

use std::collections::{BTreeMap, BTreeSet};

use id_caps::agent_delegation::AgentId;
use id_caps::role_config::RoleRegistry;
use id_caps::work_surfaces::{
    BoardDefinition, CatchUp, ConflictModel, DocumentDefinition, DocumentPermissions, EditOp,
    ItemDraft, MAX_TITLE_BYTES, Priority, ReviewState, SurfaceActor, SurfaceError, SurfaceId,
    WorkSurfaces,
};
use proptest::prelude::*;

const WORLD: &str = "studio";
const T0: u64 = 1_800_000_000;

fn setup_registry() -> Result<RoleRegistry, String> {
    let mut registry = RoleRegistry::new(WORLD);
    registry.install_starters("owner", T0);
    for (byte, role) in [
        (1u8, "participant"),
        (2u8, "participant"),
        (3u8, "observer"),
    ] {
        let outcome = registry.grant(role, AgentId([byte; 32]), "owner", T0);
        if let Err(e) = outcome.decision {
            return Err(format!("grant failed: {e:?}"));
        }
    }
    Ok(registry)
}

fn worker(byte: u8) -> SurfaceActor {
    SurfaceActor::agent(AgentId([byte; 32]), "participant")
}

fn observer() -> SurfaceActor {
    SurfaceActor::agent(AgentId([3u8; 32]), "observer")
}

fn owner() -> SurfaceActor {
    SurfaceActor::owner("owner")
}

fn non_empty_text(max_len: usize) -> impl Strategy<Value = String> {
    proptest::collection::vec(prop::char::range('a', 'z'), 1..=max_len)
        .prop_map(|chars| chars.into_iter().collect())
}

proptest! {
    #[test]
    fn prop_board_and_doc_definitions_serde_roundtrip(
        board_name in non_empty_text(16),
        doc_name in non_empty_text(16),
        lease in 1u64..86_400,
        append_only in any::<bool>(),
    ) {
        let mut board = BoardDefinition::starter(&board_name);
        board.claim_lease_secs = lease;
        let b_json = serde_json::to_string(&board).map_err(|e| TestCaseError::fail(e.to_string()))?;
        let b_dec: BoardDefinition = serde_json::from_str(&b_json).map_err(|e| TestCaseError::fail(e.to_string()))?;
        prop_assert_eq!(b_dec, board);

        let doc = DocumentDefinition {
            name: doc_name,
            conflict_model: if append_only {
                ConflictModel::AppendOnly
            } else {
                ConflictModel::LastWriterWins
            },
            roles: BTreeMap::from([(
                "participant".to_owned(),
                DocumentPermissions {
                    read: true,
                    edit: true,
                    review: true,
                },
            )]),
        };
        let d_json = serde_json::to_string(&doc).map_err(|e| TestCaseError::fail(e.to_string()))?;
        let d_dec: DocumentDefinition = serde_json::from_str(&d_json).map_err(|e| TestCaseError::fail(e.to_string()))?;
        prop_assert_eq!(d_dec, doc);
    }

    #[test]
    fn prop_board_claim_contention_stale_and_lease_expiry(
        title in non_empty_text(32),
        lease_secs in 10u64..3_600,
        delta_before in 0u64..10,
        delta_after in 0u64..60,
    ) {
        let registry = setup_registry().map_err(TestCaseError::fail)?;
        let mut surfaces = WorkSurfaces::new(WORLD);
        let mut def = BoardDefinition::starter("tasks");
        def.claim_lease_secs = lease_secs;

        let rev0 = surfaces.revision();
        let ver = surfaces
            .define_board(&owner(), def, T0)
            .map_err(|e| TestCaseError::fail(format!("{e:?}")))?;
        prop_assert_eq!(ver, 1);
        prop_assert!(surfaces.revision() > rev0);

        let item_id = surfaces
            .create_item(
                &registry,
                &worker(1),
                "tasks",
                ItemDraft {
                    title: title.clone(),
                    description: String::new(),
                    priority: Priority::Normal,
                    blocked_by: BTreeSet::new(),
                    artifacts: Vec::new(),
                },
                T0 + 1,
            )
            .map_err(|e| TestCaseError::fail(format!("{e:?}")))?;

        // Observer cannot create or claim.
        let obs_err = surfaces.claim(&registry, &observer(), "tasks", item_id, 1, T0 + 2);
        prop_assert_eq!(obs_err, Err(SurfaceError::NotPermitted));

        // Stale version is refused.
        let stale_err = surfaces.claim(&registry, &worker(1), "tasks", item_id, 99, T0 + 2);
        prop_assert!(matches!(stale_err, Err(SurfaceError::Stale { seen: 99, current: 1, .. })), "expected Stale surface error");

        // Worker 1 claims item at T0 + 2.
        let claim = surfaces
            .claim(&registry, &worker(1), "tasks", item_id, 1, T0 + 2)
            .map_err(|e| TestCaseError::fail(format!("{e:?}")))?;
        prop_assert_eq!(claim.expires_at, (T0 + 2).saturating_add(lease_secs));

        // Worker 2 is contended while lease is live.
        let contended = surfaces.claim(&registry, &worker(2), "tasks", item_id, 2, T0 + 2 + delta_before);
        prop_assert!(matches!(contended, Err(SurfaceError::Contended { .. })), "expected Contended surface error");

        // Before expiry, expire_claims removes nothing.
        let before_exp = surfaces.expire_claims(T0 + 2 + delta_before);
        prop_assert!(before_exp.is_empty());

        // At or after expiry, expire_claims frees the claim so worker 2 can claim.
        let expired = surfaces.expire_claims(claim.expires_at.saturating_add(delta_after));
        prop_assert_eq!(expired, vec![("tasks".to_owned(), item_id)]);

        let view = surfaces
            .board(&registry, &worker(2), "tasks", claim.expires_at.saturating_add(delta_after))
            .map_err(|e| TestCaseError::fail(format!("{e:?}")))?;
        let item = view
            .items
            .iter()
            .find(|i| i.id == item_id)
            .ok_or_else(|| TestCaseError::fail("item missing"))?;
        prop_assert!(item.claim.is_none());

        // Participant cannot move into closing state ("done"), but owner can.
        let close_denied = surfaces.move_item(
            &registry,
            &worker(1),
            "tasks",
            item_id,
            "done",
            item.version,
            claim.expires_at.saturating_add(delta_after).saturating_add(1),
        );
        prop_assert_eq!(close_denied, Err(SurfaceError::NotPermitted));

        let closed_ver = surfaces
            .move_item(
                &registry,
                &owner(),
                "tasks",
                item_id,
                "done",
                item.version,
                claim.expires_at.saturating_add(delta_after).saturating_add(2),
            )
            .map_err(|e| TestCaseError::fail(format!("{e:?}")))?;
        let closed_claim = surfaces.claim(
            &registry,
            &worker(2),
            "tasks",
            item_id,
            closed_ver,
            claim.expires_at.saturating_add(delta_after).saturating_add(3),
        );
        prop_assert_eq!(closed_claim, Err(SurfaceError::Closed));
    }

    #[test]
    fn prop_document_conflict_models_history_and_review_reset(
        chunks in proptest::collection::vec(non_empty_text(24), 1..=5),
    ) {
        let registry = setup_registry().map_err(TestCaseError::fail)?;
        let mut surfaces = WorkSurfaces::new(WORLD);
        let roles = BTreeMap::from([
            (
                "participant".to_owned(),
                DocumentPermissions {
                    read: true,
                    edit: true,
                    review: true,
                },
            ),
            (
                "observer".to_owned(),
                DocumentPermissions {
                    read: true,
                    edit: false,
                    review: false,
                },
            ),
        ]);

        // AppendOnly document rejects Replace.
        surfaces
            .define_document(
                &owner(),
                DocumentDefinition {
                    name: "log".to_owned(),
                    conflict_model: ConflictModel::AppendOnly,
                    roles: roles.clone(),
                },
                T0,
            )
            .map_err(|e| TestCaseError::fail(format!("{e:?}")))?;
        let wrong = surfaces.edit_document(
            &registry,
            &worker(1),
            "log",
            EditOp::Replace { text: "nope".to_owned() },
            0,
            T0 + 1,
        );
        prop_assert_eq!(wrong, Err(SurfaceError::WrongModel));

        // LastWriterWins document preserves full history and reconstructs each revision.
        surfaces
            .define_document(
                &owner(),
                DocumentDefinition {
                    name: "spec".to_owned(),
                    conflict_model: ConflictModel::LastWriterWins,
                    roles,
                },
                T0 + 2,
            )
            .map_err(|e| TestCaseError::fail(format!("{e:?}")))?;

        let mut expected_snapshots = vec![String::new()];
        let mut rev = 0u64;
        for (idx, chunk) in chunks.iter().enumerate() {
            let op = if idx % 2 == 0 {
                let mut next = expected_snapshots[idx].clone();
                next.push_str(chunk);
                expected_snapshots.push(next);
                EditOp::Append { text: chunk.clone() }
            } else {
                expected_snapshots.push(chunk.clone());
                EditOp::Replace { text: chunk.clone() }
            };
            rev = surfaces
                .edit_document(&registry, &worker(1), "spec", op, rev, T0 + 10 + idx as u64)
                .map_err(|e| TestCaseError::fail(format!("{e:?}")))?;
            prop_assert_eq!(rev, (idx + 1) as u64);
        }

        // Verify historical reconstruction at every revision 0..=rev.
        for (r, expected) in expected_snapshots.iter().enumerate() {
            let text = surfaces
                .document_at(&registry, &observer(), "spec", r as u64, T0 + 100)
                .map_err(|e| TestCaseError::fail(format!("{e:?}")))?;
            prop_assert_eq!(text, expected.clone());
        }

        // Approve current revision, then verify stale review fails and new edit resets to Draft.
        surfaces
            .review_document(&registry, &worker(1), "spec", ReviewState::Approved, rev, T0 + 101)
            .map_err(|e| TestCaseError::fail(format!("{e:?}")))?;
        let stale_rev = surfaces.review_document(&registry, &worker(1), "spec", ReviewState::InReview, 0, T0 + 102);
        prop_assert!(matches!(stale_rev, Err(SurfaceError::StaleDecision(_))));

        let next_rev = surfaces
            .edit_document(
                &registry,
                &worker(1),
                "spec",
                EditOp::Append { text: "!".to_owned() },
                rev,
                T0 + 103,
            )
            .map_err(|e| TestCaseError::fail(format!("{e:?}")))?;
        prop_assert_eq!(next_rev, rev + 1);
        let doc_view = surfaces
            .document(&registry, &observer(), "spec", T0 + 104)
            .map_err(|e| TestCaseError::fail(format!("{e:?}")))?;
        prop_assert_eq!(doc_view.review, ReviewState::Draft);
    }

    #[test]
    fn prop_catch_up_falls_back_to_snapshot_beyond_retention(
        extra_edits in 3usize..=8,
    ) {
        let registry = setup_registry().map_err(TestCaseError::fail)?;
        let mut surfaces = WorkSurfaces::with_retention(WORLD, 2);
        surfaces
            .define_document(
                &owner(),
                DocumentDefinition {
                    name: "notes".to_owned(),
                    conflict_model: ConflictModel::AppendOnly,
                    roles: BTreeMap::from([(
                        "participant".to_owned(),
                        DocumentPermissions {
                            read: true,
                            edit: true,
                            review: false,
                        },
                    )]),
                },
                T0,
            )
            .map_err(|e| TestCaseError::fail(format!("{e:?}")))?;

        let start_world_rev = surfaces.revision();
        let mut doc_rev = 0u64;
        for i in 0..extra_edits {
            doc_rev = surfaces
                .edit_document(
                    &registry,
                    &worker(1),
                    "notes",
                    EditOp::Append { text: format!("e{i}") },
                    doc_rev,
                    T0 + 1 + i as u64,
                )
                .map_err(|e| TestCaseError::fail(format!("{e:?}")))?;
        }

        let sid = SurfaceId::Document("notes".to_owned());
        let old_catch_up = surfaces
            .catch_up(&registry, &worker(1), &sid, start_world_rev, T0 + 50)
            .map_err(|e| TestCaseError::fail(format!("{e:?}")))?;
        prop_assert!(matches!(old_catch_up, CatchUp::Snapshot { .. }), "expected Snapshot catch-up");

        let current_catch_up = surfaces
            .catch_up(&registry, &worker(1), &sid, surfaces.revision(), T0 + 51)
            .map_err(|e| TestCaseError::fail(format!("{e:?}")))?;
        match current_catch_up {
            CatchUp::Diffs { changes, .. } => prop_assert!(changes.is_empty()),
            CatchUp::Snapshot { .. } => return Err(TestCaseError::fail("expected empty Diffs at current revision")),
        }
    }
}

#[test]
fn work_surfaces_rejects_bad_definitions_and_oversized_inputs() {
    let Ok(registry) = setup_registry() else {
        return;
    };
    let mut surfaces = WorkSurfaces::new(WORLD);

    // Zero lease_secs rejected.
    let mut bad_board = BoardDefinition::starter("b1");
    bad_board.claim_lease_secs = 0;
    assert_eq!(
        surfaces.define_board(&owner(), bad_board, T0),
        Err(SurfaceError::BadDefinition)
    );
    assert_eq!(SurfaceError::BadDefinition.code(), "bad_definition");

    // Closing state equal to first state rejected.
    let mut bad_close = BoardDefinition::starter("b2");
    bad_close.closing_states = vec!["todo".to_owned()];
    assert_eq!(
        surfaces.define_board(&owner(), bad_close, T0),
        Err(SurfaceError::BadDefinition)
    );

    // Oversized title rejected.
    assert!(
        surfaces
            .define_board(&owner(), BoardDefinition::starter("ok"), T0)
            .is_ok()
    );
    let over_title = "x".repeat(MAX_TITLE_BYTES + 1);
    assert_eq!(
        surfaces.create_item(
            &registry,
            &worker(1),
            "ok",
            ItemDraft {
                title: over_title,
                description: String::new(),
                priority: Priority::Normal,
                blocked_by: BTreeSet::new(),
                artifacts: Vec::new(),
            },
            T0 + 1,
        ),
        Err(SurfaceError::BadInput)
    );
}
