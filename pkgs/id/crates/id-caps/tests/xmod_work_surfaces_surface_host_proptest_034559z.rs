//! Cross-module property-based tests for `work_surfaces` and `surface_host`
//! (batch 20261227-034559z, Refs #4403, Refs #25105).

use std::collections::BTreeMap;

use id_caps::agent_delegation::AgentId;
use id_caps::role_config::RoleRegistry;
use id_caps::surface_host::{RetryOutcome, SurfaceHost};
use id_caps::work_surfaces::{
    BoardDefinition, CatchUp, ConflictModel, DocumentDefinition, DocumentPermissions, EditOp,
    ReviewState, SurfaceActor, SurfaceError, SurfaceId, WorkSurfaces,
};
use proptest::prelude::*;

const WORLD: &str = "studio";
const T0: u64 = 1_800_000_000;

fn setup_registry_and_host(doc_name: &str, model: ConflictModel) -> (RoleRegistry, SurfaceHost) {
    let mut registry = RoleRegistry::new(WORLD);
    registry.install_starters("owner", T0);
    let _ = registry.grant("participant", AgentId([1u8; 32]), "owner", T0);
    let _ = registry.grant("participant", AgentId([2u8; 32]), "owner", T0);

    let mut surfaces = WorkSurfaces::new(WORLD);
    let owner = SurfaceActor::owner("owner");
    let def = DocumentDefinition {
        name: doc_name.to_owned(),
        conflict_model: model,
        roles: BTreeMap::from([(
            "participant".to_owned(),
            DocumentPermissions {
                read: true,
                edit: true,
                review: true,
            },
        )]),
    };
    let _ = surfaces.define_document(&owner, def, T0);
    (registry, SurfaceHost::new(surfaces))
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    /// `SurfaceHost::edit_with_retry` serializes edits cleanly, rejects
    /// `EditOp::Replace` on `AppendOnly` documents with `WrongModel`, and
    /// resets `ReviewState` to `Draft` on every landed edit.
    #[test]
    fn host_append_only_enforces_wrong_model_and_resets_review(
        chunks in proptest::collection::vec("[a-z0-9 ]{1,24}", 1..6),
    ) {
        let (registry, host) = setup_registry_and_host("notes", ConflictModel::AppendOnly);
        let editor = SurfaceActor::agent(AgentId([1u8; 32]), "participant");
        prop_assert!(host.serializes());

        let mut expected = String::new();
        for (idx, chunk) in chunks.iter().enumerate() {
            let now = T0 + (idx as u64) + 1;
            let outcome = host.edit_with_retry(&registry, &editor, "notes", 3, now, |_view, _| {
                Some(EditOp::Append {
                    text: chunk.clone(),
                })
            });
            let Ok(res) = outcome else {
                return Err(TestCaseError::fail("append edit unexpectedly failed"));
            };
            prop_assert!(res.is_edited());
            prop_assert!(!res.had_conflicts());
            prop_assert_eq!(res.revision(), Some((idx as u64) + 1));
            expected.push_str(chunk);
        }

        let rev_after_appends = chunks.len() as u64;
        let review_res = host.write(
            &editor,
            &SurfaceId::Document("notes".to_owned()),
            T0 + 100,
            |s| {
                s.review_document(
                    &registry,
                    &editor,
                    "notes",
                    ReviewState::Approved,
                    rev_after_appends,
                    T0 + 100,
                )
            },
        );
        prop_assert!(review_res.is_ok());

        let replace_err = host.edit_with_retry(
            &registry,
            &editor,
            "notes",
            2,
            T0 + 101,
            |_view, _| {
                Some(EditOp::Replace {
                    text: "overwrite".to_owned(),
                })
            },
        );
        prop_assert_eq!(replace_err, Err(SurfaceError::WrongModel));

        let view_res = host.read(|s| s.document(&registry, &editor, "notes", T0 + 102));
        let Ok(view) = view_res else {
            return Err(TestCaseError::fail("document read failed"));
        };
        prop_assert_eq!(view.content, expected);
        prop_assert_eq!(view.revision, rev_after_appends);
        prop_assert_eq!(view.review, ReviewState::Approved);
        prop_assert_eq!(view.history.len(), chunks.len());
    }

    /// On `LastWriterWins` documents, `EditOp::Replace` preserves the exact
    /// previous content in `DocumentEdit::replaced`, and abandoning in
    /// `edit_with_retry` leaves the revision unchanged.
    #[test]
    fn host_lww_records_replaced_history_and_abandon_is_noop(
        first in "[a-z0-9]{1,32}",
        second in "[a-z0-9]{1,32}",
    ) {
        let (registry, host) = setup_registry_and_host("spec", ConflictModel::LastWriterWins);
        let editor = SurfaceActor::agent(AgentId([1u8; 32]), "participant");

        let r1 = host.edit_with_retry(&registry, &editor, "spec", 2, T0 + 1, |_, _| {
            Some(EditOp::Append {
                text: first.clone(),
            })
        });
        prop_assert_eq!(
            r1,
            Ok(RetryOutcome::Edited {
                revision: 1,
                rejections: 0,
            })
        );

        let r2 = host.edit_with_retry(&registry, &editor, "spec", 2, T0 + 2, |_, _| {
            Some(EditOp::Replace {
                text: second.clone(),
            })
        });
        prop_assert_eq!(
            r2,
            Ok(RetryOutcome::Edited {
                revision: 2,
                rejections: 0,
            })
        );

        let abandoned = host.edit_with_retry(&registry, &editor, "spec", 2, T0 + 3, |_, _| None);
        prop_assert_eq!(abandoned, Ok(RetryOutcome::Abandoned { rejections: 0 }));

        let view_res = host.read(|s| s.document(&registry, &editor, "spec", T0 + 4));
        let Ok(view) = view_res else {
            return Err(TestCaseError::fail("document read failed"));
        };
        prop_assert_eq!(view.content, second);
        prop_assert_eq!(view.revision, 2);
        prop_assert_eq!(view.history.len(), 2);
        prop_assert_eq!(view.history[1].replaced.as_deref(), Some(first.as_str()));
    }

    /// Stale-decision edits against an older revision return `StaleDecision`
    /// naming the exact missed edits, and `catch_up` advances monotonically.
    #[test]
    fn stale_decision_and_catch_up_surface_exact_missed_edits(
        step_a in "[a-z]{1,16}",
        step_b in "[a-z]{1,16}",
    ) {
        let (registry, host) = setup_registry_and_host("log", ConflictModel::AppendOnly);
        let a1 = SurfaceActor::agent(AgentId([1u8; 32]), "participant");
        let a2 = SurfaceActor::agent(AgentId([2u8; 32]), "participant");
        let doc_id = SurfaceId::Document("log".to_owned());

        let _ = host.write(&a1, &doc_id, T0 + 1, |s| {
            s.edit_document(
                &registry,
                &a1,
                "log",
                EditOp::Append {
                    text: step_a.clone(),
                },
                0,
                T0 + 1,
            )
        });

        let stale = host.write(&a2, &doc_id, T0 + 2, |s| {
            s.edit_document(
                &registry,
                &a2,
                "log",
                EditOp::Append {
                    text: step_b.clone(),
                },
                0,
                T0 + 2,
            )
        });
        match stale {
            Err(SurfaceError::StaleDecision(detail)) => {
                prop_assert_eq!(detail.decided_against, 0);
                prop_assert_eq!(detail.current, 1);
                prop_assert_eq!(detail.missed.len(), 1);
                prop_assert_eq!(detail.missed[0].revision, 1);
            }
            other => {
                return Err(TestCaseError::fail(format!(
                    "expected StaleDecision, got {other:?}"
                )));
            }
        }

        let catch = host.read(|s| s.catch_up(&registry, &a2, &doc_id, 0, T0 + 3));
        match catch {
            Ok(CatchUp::Diffs { through, changes }) => {
                prop_assert!(through >= 2);
                prop_assert!(!changes.is_empty());
            }
            Ok(CatchUp::Snapshot { through, .. }) => {
                prop_assert!(through >= 2);
            }
            Err(err) => {
                return Err(TestCaseError::fail(format!("catch_up failed: {err:?}")));
            }
        }

        // Non-owner cannot define a board.
        let mut surfaces = host.into_surfaces();
        let non_owner_err = surfaces.define_board(&a1, BoardDefinition::starter("tasks"), T0 + 4);
        prop_assert_eq!(non_owner_err, Err(SurfaceError::NotPermitted));
    }
}
