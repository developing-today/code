//! Contract tests pinning `id_caps::surface_host` against the
//! `WANTS_PROTOCOL.md` shared-surface single-writer & retry specification.
//!
//! `WANTS_PROTOCOL.md` currently has zero references to `surface_host`
//! (`EVENT_HOST_REFUSED`, `RetryOutcome`, and `SurfaceHost`). These tests
//! lock the existing single-writer serialization, stale-decision refusal
//! with missed history, bounded `edit_with_retry` reconciliation and
//! abandonment, poisoned-host fail-closed `HostCannotSerialize` refusal
//! with audit recording, read availability, and restart recovery via
//! `into_surfaces` until `WANTS_PROTOCOL.md` documents the surface-host
//! contract.

use std::collections::BTreeMap;

use id_caps::agent_delegation::AgentId;
use id_caps::role_config::RoleRegistry;
use id_caps::surface_host::{EVENT_HOST_REFUSED, RetryOutcome, SurfaceHost};
use id_caps::work_surfaces::{
    ConflictModel, DocumentDefinition, DocumentPermissions, EVENT_DOCUMENT_EDIT, EditOp,
    SurfaceActor, SurfaceError, SurfaceId, WorkSurfaces,
};
use proptest::prelude::*;

const WORLD: &str = "studio";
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

fn plan_id() -> SurfaceId {
    SurfaceId::Document("plan".to_owned())
}

fn replace(text: &str) -> EditOp {
    EditOp::Replace {
        text: text.to_owned(),
    }
}

fn sample_registry() -> Result<RoleRegistry, String> {
    let mut registry = RoleRegistry::new(WORLD);
    registry.install_starters("owner", T0);
    for byte in 1u8..=4 {
        let outcome = registry.grant("participant", agent(byte), "owner", T0);
        if outcome.decision.is_err() {
            return Err(format!("failed to grant participant role to agent {byte}"));
        }
    }
    Ok(registry)
}

fn sample_host() -> Result<SurfaceHost, String> {
    let mut surfaces = WorkSurfaces::new(WORLD);
    let doc = DocumentDefinition {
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
    surfaces
        .define_document(&owner(), doc, T0)
        .map_err(|err| format!("define_document: {err:?}"))?;
    Ok(SurfaceHost::new(surfaces))
}

fn audit_outcomes(host: &SurfaceHost, kind: &str) -> Vec<String> {
    host.read(|s| {
        s.events()
            .iter()
            .filter(|ev| ev.kind == kind)
            .map(|ev| ev.outcome.clone())
            .collect()
    })
}

#[test]
fn event_host_refused_and_retry_outcome_helpers_are_stable() {
    assert_eq!(EVENT_HOST_REFUSED, "surface.host.refused");

    let clean = RetryOutcome::Edited {
        revision: 1,
        rejections: 0,
    };
    assert!(clean.is_edited());
    assert!(!clean.is_abandoned());
    assert_eq!(clean.revision(), Some(1));
    assert_eq!(clean.rejections(), 0);
    assert!(!clean.had_conflicts());

    let contended = RetryOutcome::Edited {
        revision: 5,
        rejections: 2,
    };
    assert!(contended.is_edited());
    assert!(!contended.is_abandoned());
    assert_eq!(contended.revision(), Some(5));
    assert_eq!(contended.rejections(), 2);
    assert!(contended.had_conflicts());

    let abandoned = RetryOutcome::Abandoned { rejections: 1 };
    assert!(!abandoned.is_edited());
    assert!(abandoned.is_abandoned());
    assert_eq!(abandoned.revision(), None);
    assert_eq!(abandoned.rejections(), 1);
    assert!(abandoned.had_conflicts());
}

#[test]
fn stale_decision_returns_missed_history_without_silent_merge_and_audits_refusal()
-> Result<(), String> {
    let reg = sample_registry()?;
    let host = sample_host()?;
    assert!(host.serializes());

    let seen = host
        .read(|s| s.document(&reg, &editor(1), "plan", T0))
        .map_err(|err| format!("initial read: {err:?}"))?
        .revision;
    assert_eq!(seen, 0);

    let first = host
        .write(&editor(1), &plan_id(), T0 + 1, |s| {
            s.edit_document(&reg, &editor(1), "plan", replace("draft-a"), seen, T0 + 1)
        })
        .map_err(|err| format!("first write: {err:?}"))?;
    assert_eq!(first, 1);

    let second = host.write(&editor(2), &plan_id(), T0 + 2, |s| {
        s.edit_document(&reg, &editor(2), "plan", replace("draft-b"), seen, T0 + 2)
    });
    let stale = match second {
        Err(SurfaceError::StaleDecision(stale)) => stale,
        other => return Err(format!("expected StaleDecision, got {other:?}")),
    };
    assert_eq!((stale.decided_against, stale.current), (0, 1));
    assert_eq!(stale.surface, plan_id());
    assert_eq!(stale.missed.len(), 1);
    assert_eq!(stale.missed[0].author, editor(1));
    assert_eq!(stale.missed[0].op, replace("draft-a"));

    let view = host
        .read(|s| s.document(&reg, &editor(2), "plan", T0 + 2))
        .map_err(|err| format!("post-refusal read: {err:?}"))?;
    assert_eq!(view.content, "draft-a");
    assert_eq!(view.revision, 1);

    assert_eq!(
        audit_outcomes(&host, EVENT_DOCUMENT_EDIT),
        ["executed", "refused:stale_decision"]
    );

    let reconciled = host
        .write(&editor(2), &plan_id(), T0 + 3, |s| {
            s.edit_document(
                &reg,
                &editor(2),
                "plan",
                replace("draft-a + draft-b"),
                stale.current,
                T0 + 3,
            )
        })
        .map_err(|err| format!("reconciled write: {err:?}"))?;
    assert_eq!(reconciled, 2);
    Ok(())
}

#[test]
fn edit_with_retry_reconciles_missed_edits_and_supports_abandonment() -> Result<(), String> {
    let reg = sample_registry()?;
    let host = sample_host()?;

    // Case 1: One concurrent write forces a retry, then reconciliation lands cleanly.
    let mut injected = false;
    let outcome = host
        .edit_with_retry(&reg, &editor(2), "plan", 4, T0 + 1, |view, refused| {
            if !injected && refused.is_none() {
                injected = true;
                let _ = host.write(&editor(1), &plan_id(), T0 + 1, |s| {
                    s.edit_document(&reg, &editor(1), "plan", replace("v1"), 0, T0 + 1)
                });
            }
            Some(replace(&format!("{}+v2", view.content)))
        })
        .map_err(|err| format!("edit_with_retry should reconcile: {err:?}"))?;
    assert_eq!(
        outcome,
        RetryOutcome::Edited {
            revision: 2,
            rejections: 1,
        }
    );
    assert!(outcome.had_conflicts());

    let view = host
        .read(|s| s.document(&reg, &editor(2), "plan", T0 + 2))
        .map_err(|err| format!("read after retry: {err:?}"))?;
    assert_eq!(view.content, "v1+v2");

    // Case 2: Callback observes missed edit and chooses to abandon (returns None).
    let mut injected_abort = false;
    let abandoned = host
        .edit_with_retry(&reg, &editor(3), "plan", 4, T0 + 3, |view, refused| {
            if view.content == "already-done" {
                return None;
            }
            if !injected_abort && refused.is_none() {
                injected_abort = true;
                let _ = host.write(&editor(1), &plan_id(), T0 + 3, |s| {
                    s.edit_document(
                        &reg,
                        &editor(1),
                        "plan",
                        replace("already-done"),
                        view.revision,
                        T0 + 3,
                    )
                });
            }
            Some(replace("already-done"))
        })
        .map_err(|err| format!("abandonment should succeed: {err:?}"))?;
    assert_eq!(abandoned, RetryOutcome::Abandoned { rejections: 1 });
    assert!(abandoned.is_abandoned());
    assert_eq!(abandoned.revision(), None);
    Ok(())
}

#[test]
fn edit_with_retry_bounds_attempts_and_returns_last_stale_decision() -> Result<(), String> {
    let reg = sample_registry()?;
    let host = sample_host()?;

    let mut attempts = 0u32;
    let res = host.edit_with_retry(&reg, &editor(2), "plan", 3, T0, |view, _| {
        attempts += 1;
        let _ = host.write(&editor(1), &plan_id(), T0, |s| {
            s.edit_document(
                &reg,
                &editor(1),
                "plan",
                replace(&format!("racer-{attempts}")),
                view.revision,
                T0,
            )
        });
        Some(replace("contender"))
    });
    let stale = match res {
        Err(SurfaceError::StaleDecision(stale)) => stale,
        other => return Err(format!("expected bounded StaleDecision, got {other:?}")),
    };
    assert_eq!(attempts, 3);
    assert_eq!(stale.current, 3);
    Ok(())
}

#[test]
fn poisoned_host_refuses_writes_audits_event_allows_reads_and_recovers_on_restart()
-> Result<(), String> {
    let reg = sample_registry()?;
    let host = sample_host()?;

    host.write(&editor(1), &plan_id(), T0, |s| {
        s.edit_document(&reg, &editor(1), "plan", replace("saved"), 0, T0)
    })
    .map_err(|err| format!("seed write: {err:?}"))?;

    // Poison the single-writer mutex without invoking panic!().
    let crashed = std::thread::scope(|scope| {
        scope
            .spawn(|| {
                host.write(
                    &editor(1),
                    &plan_id(),
                    T0,
                    |_| -> Result<(), SurfaceError> {
                        std::panic::resume_unwind(Box::new("simulated mid-write crash"))
                    },
                )
            })
            .join()
    });
    assert!(crashed.is_err());
    assert!(!host.serializes());

    let refused_write = host.write(&editor(2), &plan_id(), T0 + 1, |s| {
        s.edit_document(&reg, &editor(2), "plan", replace("blocked"), 1, T0 + 1)
    });
    assert_eq!(refused_write, Err(SurfaceError::HostCannotSerialize));

    let refused_retry = host.edit_with_retry(&reg, &editor(2), "plan", 2, T0 + 1, |_, _| {
        Some(replace("blocked"))
    });
    assert_eq!(refused_retry, Err(SurfaceError::HostCannotSerialize));

    assert_eq!(
        audit_outcomes(&host, EVENT_HOST_REFUSED),
        ["refused:host_cannot_serialize"; 2]
    );

    // Reads continue working even while write serialization is poisoned.
    let view = host
        .read(|s| s.document(&reg, &editor(2), "plan", T0 + 1))
        .map_err(|err| format!("read on poisoned host: {err:?}"))?;
    assert_eq!(view.content, "saved");
    assert_eq!(view.revision, 1);

    // Restarting from into_surfaces restores serialization.
    let restarted = SurfaceHost::new(host.into_surfaces());
    assert!(restarted.serializes());
    let rev = restarted
        .write(&editor(2), &plan_id(), T0 + 2, |s| {
            s.edit_document(&reg, &editor(2), "plan", replace("recovered"), 1, T0 + 2)
        })
        .map_err(|err| format!("post-restart write: {err:?}"))?;
    assert_eq!(rev, 2);
    Ok(())
}

proptest! {
    #[test]
    fn retry_outcome_helpers_satisfy_partition_and_conflict_invariants(
        revision in any::<u64>(),
        rejections in any::<u32>(),
        edited in any::<bool>(),
    ) {
        let outcome = if edited {
            RetryOutcome::Edited {
                revision,
                rejections,
            }
        } else {
            RetryOutcome::Abandoned { rejections }
        };
        prop_assert_eq!(outcome.is_edited(), edited);
        prop_assert_eq!(outcome.is_abandoned(), !edited);
        prop_assert_eq!(outcome.revision(), if edited { Some(revision) } else { None });
        prop_assert_eq!(outcome.rejections(), rejections);
        prop_assert_eq!(outcome.had_conflicts(), rejections > 0);
    }
}
