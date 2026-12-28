//! Cross-module property-based tests for `platform_context` and `task_delegation`.
//!
//! Producer telemetry:
//! - Active model: Gemini (the executing runtime exposes only the generic name `Gemini`)
//! - Run timestamp (UTC): 2026-12-27T14:33:57Z
//! - Run timestamp (America/Chicago): 2026-12-27T08:33:57-06:00
//! - Randomization seed: Gemini|2026-12-27T14:33:57Z|2026-12-27T08:33:57-06:00

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeSet;

use id_caps::agent_delegation::AgentId;
use id_caps::declaration::ContractVersion;
use id_caps::platform_context::{
    CeilingTable, CeilingViolation, ContextError, LibraryManifest, PlatformContext, PlatformTarget,
    check_library,
};
use id_caps::role_config::RoleRegistry;
use id_caps::task_delegation::{
    Assignee, DELEGATION_STATES, TaskDelegation, delegation_board,
};
use id_caps::work_surfaces::{ItemDraft, SurfaceActor, WorkSurfaces};
use proptest::prelude::*;

const WORLD: &str = "studio";
const T0: u64 = 1_800_000_000;
const BOARD: &str = "work";

fn make_delegation_env() -> (RoleRegistry, WorkSurfaces, TaskDelegation) {
    let mut registry = RoleRegistry::new(WORLD);
    registry.install_starters("owner", T0);
    let mut reviewer = registry.record("participant").unwrap().definition.clone();
    reviewer.name = "reviewer".to_owned();
    assert!(registry.upsert(reviewer, "owner", T0).decision.is_ok());
    for (byte, role) in [(1u8, "participant"), (4u8, "reviewer"), (5u8, "observer")] {
        assert!(
            registry
                .grant(role, AgentId([byte; 32]), "owner", T0)
                .decision
                .is_ok()
        );
    }
    let mut surfaces = WorkSurfaces::new(WORLD);
    surfaces
        .define_board(&SurfaceActor::owner("owner"), delegation_board(BOARD), T0)
        .unwrap();
    (registry, surfaces, TaskDelegation::new(WORLD))
}

proptest! {
    #[test]
    fn platform_context_ceiling_grant_narrow_and_no_widening(
        major in 1u32..=10u32,
        minor in 0u32..=20u32,
        include_net in any::<bool>(),
    ) {
        let target = PlatformTarget::new("roc", ContractVersion { major, minor });
        let mut table = CeilingTable::new();
        let mut ceiling = BTreeSet::from(["clock.read".to_owned(), "log.write".to_owned()]);
        if include_net {
            ceiling.insert("net.fetch".to_owned());
        }
        table.set(target.clone(), ceiling.clone());
        prop_assert_eq!(table.ceiling(&target), Some(&ceiling));

        let manifest = LibraryManifest {
            name: "demo-lib".to_owned(),
            requires: BTreeSet::from(["clock.read".to_owned(), "net.fetch".to_owned()]),
            targets: vec![target.clone()],
        };
        // check_library now returns the violation list directly (empty = within ceiling).
        let check = check_library(&manifest, &table);
        if include_net {
            prop_assert!(check.is_empty());
        } else {
            let errs = check;
            prop_assert!(errs.iter().any(|e| matches!(e, CeilingViolation::AboveCeiling { .. })), "expected CeilingViolation::AboveCeiling");
        }

        // Granting within ceiling succeeds; narrowing works; widening fails closed.
        let ctx = PlatformContext::grant(
            &table,
            target.clone(),
            BTreeSet::from(["clock.read".to_owned(), "log.write".to_owned()]),
        )
        .unwrap();
        prop_assert!(ctx.require("clock.read").is_ok());
        prop_assert!(matches!(
            ctx.require("fs.write"),
            Err(ContextError::NotGranted { .. })
        ), "expected Err(ContextError::NotGranted)");

        let narrowed = ctx
            .narrow(BTreeSet::from(["clock.read".to_owned()]))
            .unwrap();
        prop_assert!(narrowed.require("clock.read").is_ok());
        prop_assert!(matches!(
            narrowed.require("log.write"),
            Err(ContextError::NotGranted { .. })
        ), "expected Err(ContextError::NotGranted)");
        prop_assert!(matches!(
            narrowed.narrow(BTreeSet::from([
                "clock.read".to_owned(),
                "log.write".to_owned(),
            ])),
            Err(ContextError::Widening { .. })
        ), "expected Err(ContextError::Widening)");
    }

    #[test]
    fn task_delegation_create_assign_and_event_audit_invariants(
        title_suffix in "[a-z0-9]{1,12}",
        assign_specific_agent in any::<bool>(),
        dt in 0u64..=3600u64,
    ) {
        let (registry, mut surfaces, mut delegation) = make_delegation_env();
        let owner = SurfaceActor::owner("owner");
        let assignee = if assign_specific_agent {
            Assignee::Agent {
                agent: AgentId([1u8; 32]).to_hex(),
                role: "participant".to_owned(),
            }
        } else {
            Assignee::role("participant")
        };
        prop_assert_eq!(assignee.acting_role(), "participant");
        prop_assert!(DELEGATION_STATES.contains(&"done"));

        let draft = ItemDraft {
            title: format!("task-{title_suffix}"),
            ..ItemDraft::default()
        };
        let now = T0.saturating_add(dt);
        let item_id = delegation
            .create(
                &mut surfaces,
                &registry,
                &owner,
                None,
                BOARD,
                draft,
                assignee.clone(),
                now,
            )
            .unwrap();

        let record = delegation.assignment(BOARD, item_id).unwrap();
        prop_assert_eq!(&record.assignee, &assignee);
        prop_assert!(!delegation.events().is_empty());
    }

    #[test]
    fn platform_context_gates_delegation_capability_before_task_creation(
        major in 1u32..=5u32,
        grant_delegate_cap in any::<bool>(),
        title_suffix in "[a-z]{2,8}",
    ) {
        let target = PlatformTarget::new("roc", ContractVersion { major, minor: 0 });
        let mut table = CeilingTable::new();
        table.set(
            target.clone(),
            BTreeSet::from(["task.delegate".to_owned(), "clock.read".to_owned()]),
        );
        let requested = if grant_delegate_cap {
            BTreeSet::from(["task.delegate".to_owned()])
        } else {
            BTreeSet::from(["clock.read".to_owned()])
        };
        let ctx = PlatformContext::grant(&table, target, requested).unwrap();

        let (registry, mut surfaces, mut delegation) = make_delegation_env();
        if ctx.require("task.delegate").is_ok() {
            let item_id = delegation
                .create(
                    &mut surfaces,
                    &registry,
                    &SurfaceActor::owner("owner"),
                    None,
                    BOARD,
                    ItemDraft {
                        title: format!("gated-{title_suffix}"),
                        ..ItemDraft::default()
                    },
                    Assignee::role("participant"),
                    T0,
                )
                .unwrap();
            prop_assert!(delegation.assignment(BOARD, item_id).is_some());
        } else {
            prop_assert!(!grant_delegate_cap);
            prop_assert!(delegation.events().is_empty());
        }
    }
}
