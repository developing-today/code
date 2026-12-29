//! Property-based tests for `id_caps::surface_host`.

use std::collections::BTreeMap;
use std::panic::{AssertUnwindSafe, catch_unwind};

use id_caps::agent_delegation::AgentId;
use id_caps::role_config::RoleRegistry;
use id_caps::surface_host::{EVENT_HOST_REFUSED, RetryOutcome, SurfaceHost};
use id_caps::work_surfaces::{
    ConflictModel, DocumentDefinition, DocumentPermissions, EditOp, SurfaceActor, SurfaceError,
    SurfaceId, WorkSurfaces,
};
use proptest::prelude::*;

const WORLD: &str = "prop-studio";
const T0: u64 = 1_800_000_000;

fn agent(byte: u8) -> AgentId {
    AgentId([byte; 32])
}

fn editor(byte: u8) -> SurfaceActor {
    SurfaceActor::agent(agent(byte), "participant")
}

fn owner() -> SurfaceActor {
    SurfaceActor::owner("owner")
}

fn registry() -> RoleRegistry {
    let mut reg = RoleRegistry::new(WORLD);
    reg.install_starters("owner", T0);
    for byte in 1_u8..=4_u8 {
        let granted = reg.grant("participant", agent(byte), "owner", T0);
        assert!(granted.decision.is_ok());
    }
    reg
}

fn doc_host() -> Result<SurfaceHost, TestCaseError> {
    let mut surfaces = WorkSurfaces::new(WORLD);
    let def = DocumentDefinition {
        name: "plan".to_owned(),
        conflict_model: ConflictModel::LastWriterWins,
        roles: BTreeMap::from([(
            "participant".to_owned(),
            DocumentPermissions {
                read: true,
                edit: true,
                review: true,
            },
        )]),
    };
    surfaces.define_document(&owner(), def, T0).map_err(|err| {
        TestCaseError::fail(format!(
            "expected: document definition succeeds, got {err:?}"
        ))
    })?;
    Ok(SurfaceHost::new(surfaces))
}

fn plan_id() -> SurfaceId {
    SurfaceId::Document("plan".to_owned())
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn sequential_writes_advance_revision_monotonically(
        edits in prop::collection::vec("[a-z0-9 _-]{1,24}", 1..=8),
    ) {
        let reg = registry();
        let host = doc_host()?;
        prop_assert!(host.serializes());

        for (idx, text) in edits.iter().enumerate() {
            let expected_rev = idx as u64;
            let now = T0 + expected_rev + 1;
            let written = host.write(&editor(1), &plan_id(), now, |s| {
                s.edit_document(
                    &reg,
                    &editor(1),
                    "plan",
                    EditOp::Replace { text: text.clone() },
                    expected_rev,
                    now,
                )
            });
            prop_assert_eq!(written, Ok(expected_rev + 1));
        }

        let view = host
            .read(|s| s.document(&reg, &editor(1), "plan", T0 + 100))
            .map_err(|err| TestCaseError::fail(format!("expected: document read succeeds, got {err:?}")))?;
        prop_assert_eq!(view.revision, edits.len() as u64);
        prop_assert_eq!(view.content, edits[edits.len() - 1].clone());
    }

    #[test]
    fn stale_revision_write_reports_exact_missed_history(
        steps in 1_usize..=6_usize,
        stale_offset in 0_usize..6_usize,
    ) {
        let stale_rev = (stale_offset % steps) as u64;
        let reg = registry();
        let host = doc_host()?;

        for idx in 0..steps {
            let rev = idx as u64;
            let now = T0 + rev + 1;
            let res = host.write(&editor(1), &plan_id(), now, |s| {
                s.edit_document(
                    &reg,
                    &editor(1),
                    "plan",
                    EditOp::Replace {
                        text: format!("rev-{idx}"),
                    },
                    rev,
                    now,
                )
            });
            prop_assert_eq!(res, Ok(rev + 1));
        }

        let rejected = host.write(&editor(2), &plan_id(), T0 + 50, |s| {
            s.edit_document(
                &reg,
                &editor(2),
                "plan",
                EditOp::Replace {
                    text: "stale-edit".to_owned(),
                },
                stale_rev,
                T0 + 50,
            )
        });

        match rejected {
            Err(SurfaceError::StaleDecision(stale)) => {
                prop_assert_eq!(stale.decided_against, stale_rev);
                prop_assert_eq!(stale.current, steps as u64);
                prop_assert_eq!(stale.surface, plan_id());
                prop_assert_eq!(stale.missed.len(), steps - (stale_rev as usize));
            }
            other => prop_assert!(false, "expected StaleDecision, got {other:?}"),
        }
    }

    #[test]
    fn edit_with_retry_lands_or_abandons_without_spurious_rejections(
        text in "[a-z0-9 _-]{1,24}",
        should_abandon in any::<bool>(),
        max_attempts in 1_u32..=5_u32,
    ) {
        let reg = registry();
        let host = doc_host()?;

        let outcome = host.edit_with_retry(
            &reg,
            &editor(1),
            "plan",
            max_attempts,
            T0 + 1,
            |_view, refused| {
                assert!(refused.is_none());
                if should_abandon {
                    None
                } else {
                    Some(EditOp::Replace { text: text.clone() })
                }
            },
        );

        if should_abandon {
            prop_assert_eq!(outcome, Ok(RetryOutcome::Abandoned { rejections: 0 }));
            let view = host
                .read(|s| s.document(&reg, &editor(1), "plan", T0 + 2))
                .map_err(|err| TestCaseError::fail(format!("expected: read succeeds, got {err:?}")))?;
            prop_assert_eq!(view.revision, 0);
        } else {
            prop_assert_eq!(
                outcome,
                Ok(RetryOutcome::Edited {
                    revision: 1,
                    rejections: 0,
                })
            );
            let view = host
                .read(|s| s.document(&reg, &editor(1), "plan", T0 + 2))
                .map_err(|err| TestCaseError::fail(format!("expected: read succeeds, got {err:?}")))?;
            prop_assert_eq!(view.revision, 1);
            prop_assert_eq!(view.content, text.clone());
        }
    }

    #[test]
    fn edit_with_retry_exhausts_exact_max_attempts_under_persistent_conflict(
        max_attempts in 1_u32..=5_u32,
    ) {
        let reg = registry();
        let host = doc_host()?;
        let mut seen_calls = 0_u32;

        let result = host.edit_with_retry(
            &reg,
            &editor(1),
            "plan",
            max_attempts,
            T0 + 10,
            |view, refused| {
                seen_calls += 1;
                if seen_calls == 1 {
                    assert!(refused.is_none());
                } else {
                    assert!(refused.is_some());
                }
                // Advance the surface before returning the op so the write is stale.
                let raced = host.write(&editor(2), &plan_id(), T0 + 10 + u64::from(seen_calls), |s| {
                    s.edit_document(
                        &reg,
                        &editor(2),
                        "plan",
                        EditOp::Replace {
                            text: format!("racer-{seen_calls}"),
                        },
                        view.revision,
                        T0 + 10 + u64::from(seen_calls),
                    )
                });
                assert!(raced.is_ok());
                Some(EditOp::Replace {
                    text: format!("contender-{seen_calls}"),
                })
            },
        );

        prop_assert_eq!(seen_calls, max_attempts);
        prop_assert!(matches!(result, Err(SurfaceError::StaleDecision(_))));
    }

    #[test]
    #[expect(clippy::panic, reason = "simulate a panic while the writer holds the lock")]
    fn poisoned_host_refuses_writes_audits_and_recovers_via_into_surfaces(
        refused_writes in 1_usize..=4_usize,
        recovery_text in "[a-z0-9]{1,16}",
    ) {
        let reg = registry();
        let host = doc_host()?;

        let poisoned = catch_unwind(AssertUnwindSafe(|| {
            let _ = host.write(&editor(1), &plan_id(), T0 + 1, |_s| -> Result<(), SurfaceError> {
                panic!("simulated mid-write panic");
            });
        }));
        prop_assert!(poisoned.is_err());
        prop_assert!(!host.serializes());

        for idx in 0..refused_writes {
            let res = host.write(&editor(1), &plan_id(), T0 + 10 + idx as u64, |_s| Ok(1_u64));
            prop_assert_eq!(res, Err(SurfaceError::HostCannotSerialize));
        }

        // Reads still succeed and observe every audited host refusal.
        let refusal_events = host.read(|s| {
            s.events()
                .iter()
                .filter(|e| e.kind == EVENT_HOST_REFUSED)
                .count()
        });
        prop_assert_eq!(refusal_events, refused_writes);

        // Restarting via into_surfaces restores serialization.
        let restarted = SurfaceHost::new(host.into_surfaces());
        prop_assert!(restarted.serializes());
        let rev = restarted.write(&editor(1), &plan_id(), T0 + 100, |s| {
            s.edit_document(
                &reg,
                &editor(1),
                "plan",
                EditOp::Replace {
                    text: recovery_text.clone(),
                },
                0,
                T0 + 100,
            )
        });
        prop_assert_eq!(rev, Ok(1));
    }
}
