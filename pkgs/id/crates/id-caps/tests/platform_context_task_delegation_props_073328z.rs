//! Property-based tests for `platform_context` and `task_delegation` (`073328z`).
//!
//! Refs #4403, Refs #25105.

use std::collections::BTreeSet;

use proptest::prelude::*;

use id_caps::agent_delegation::AgentId;
use id_caps::agent_quota_ledger::AgentQuotaLedger;
use id_caps::declaration::ContractVersion;
use id_caps::mcp_policy::Quota;
use id_caps::platform_context::{
    CeilingTable, CeilingViolation, ContextError, LibraryManifest, PlatformContext, PlatformTarget,
    check_library,
};
use id_caps::role_config::{QuotaClass, RoleRegistry};
use id_caps::task_delegation::{
    Assignee, DelegationError, MAX_REASON_BYTES, TASK_ACT_CHARGE, TaskDelegation, delegation_board,
};
use id_caps::work_surfaces::{ItemDraft, SurfaceActor, WorkSurfaces};

const WORLD: &str = "studio";
const BOARD: &str = "work";
const T0: u64 = 1_800_000_000;

fn cap_set_strategy() -> impl Strategy<Value = BTreeSet<String>> {
    prop::collection::btree_set("[a-z]{2,6}\\.[a-z]{2,6}", 0..=6)
}

fn setup_delegation() -> (RoleRegistry, WorkSurfaces, TaskDelegation) {
    let mut registry = RoleRegistry::new(WORLD);
    registry.install_starters("owner", T0);
    let _ = registry.grant("participant", AgentId([1u8; 32]), "owner", T0);
    let _ = registry.grant("participant", AgentId([2u8; 32]), "owner", T0);
    let _ = registry.grant("observer", AgentId([5u8; 32]), "owner", T0);
    let mut surfaces = WorkSurfaces::new(WORLD);
    let _ = surfaces.define_board(&SurfaceActor::owner("owner"), delegation_board(BOARD), T0);
    (registry, surfaces, TaskDelegation::new(WORLD))
}

fn make_ledger(byte: u8, role: &str, tool_calls: u64) -> AgentQuotaLedger {
    AgentQuotaLedger::open(
        [byte; 32],
        WORLD,
        role,
        QuotaClass {
            budget: Quota {
                frames: 0,
                tool_calls,
                program_invocations: 0,
            },
            replenishment: None,
        },
        T0,
    )
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    /// `PlatformContext::grant` succeeds iff requested capabilities are a subset of the target's
    /// ceiling, and `narrow` enforces monotonic attenuation (rejecting any widening).
    #[test]
    fn platform_context_grant_and_monotonic_narrow(
        major in 0u32..=10u32,
        minor in 0u32..=20u32,
        ceiling in cap_set_strategy(),
        requested in cap_set_strategy(),
        narrowed in cap_set_strategy(),
    ) {
        let target = PlatformTarget::new("gemini", ContractVersion { major, minor });
        let mut table = CeilingTable::new();
        table.set(target.clone(), ceiling.iter().cloned());

        let expected_over: BTreeSet<String> = requested.difference(&ceiling).cloned().collect();
        let manifest = LibraryManifest {
            name: "lib".to_owned(),
            requires: requested.clone(),
            targets: vec![target.clone()],
        };
        let violations = check_library(&manifest, &table);
        prop_assert_eq!(violations.len(), expected_over.len());

        let grant_res = PlatformContext::grant(&table, target.clone(), requested.iter().cloned());
        if expected_over.is_empty() {
            let ctx = match grant_res {
                Ok(c) => c,
                Err(e) => return Err(TestCaseError::fail(format!("unexpected grant err: {e:?}"))),
            };
            prop_assert_eq!(ctx.target(), &target);
            prop_assert_eq!(ctx.granted(), &requested);

            for cap in &requested {
                prop_assert!(ctx.require(cap).is_ok());
            }
            prop_assert_eq!(
                ctx.require("definitely.not.granted"),
                Err(ContextError::NotGranted("definitely.not.granted".to_owned()))
            );

            // Monotonic attenuation via narrow.
            let extra: BTreeSet<String> = narrowed.difference(&requested).cloned().collect();
            let narrow_res = ctx.narrow(narrowed.iter().cloned());
            if extra.is_empty() {
                let child = match narrow_res {
                    Ok(c) => c,
                    Err(e) => return Err(TestCaseError::fail(format!("unexpected narrow err: {e:?}"))),
                };
                prop_assert!(child.granted().is_subset(ctx.granted()));
                prop_assert_eq!(child.granted(), &narrowed);
            } else {
                prop_assert!(matches!(narrow_res, Err(ContextError::Widening(_))), "expected Err(ContextError::Widening)");
            }
        } else {
            prop_assert!(matches!(grant_res, Err(ContextError::Ceiling(_))), "expected Err(ContextError::Ceiling)");
        }
    }

    /// Unknown targets always fail closed with `CeilingViolation::UnknownTarget`.
    #[test]
    fn platform_context_unknown_target_fails_closed(
        platform in "[a-z]{3,10}",
        major in 0u32..=5u32,
        minor in 0u32..=5u32,
    ) {
        let table = CeilingTable::new();
        let target = PlatformTarget::new(platform, ContractVersion { major, minor });
        let grant_res = PlatformContext::grant(&table, target.clone(), ["kv.read"]);
        prop_assert_eq!(
            grant_res,
            Err(ContextError::Ceiling(vec![CeilingViolation::UnknownTarget(target)]))
        );
    }

    /// `TaskDelegation::create` rejects malformed agent hex IDs and non-claiming roles
    /// without charging the actor's quota ledger.
    #[test]
    fn task_delegation_rejects_bad_assignee_without_charging(
        bad_agent in "[0-9A-Za-z]{0,63}",
        title in "[a-z][a-z0-9 _-]{0,20}",
    ) {
        let (registry, mut surfaces, mut tasks) = setup_delegation();
        let creator = SurfaceActor::agent(AgentId([1u8; 32]), "participant");
        let mut ledger = make_ledger(1, "participant", 5);
        let draft = ItemDraft {
            title,
            ..ItemDraft::default()
        };

        // Non-64-char lowercase hex agent id must be rejected with NotAssignee and 0 charge.
        let res = tasks.create(
            &mut surfaces,
            &registry,
            &creator,
            Some(&mut ledger),
            BOARD,
            draft.clone(),
            Assignee::Agent {
                agent: bad_agent,
                role: "participant".to_owned(),
            },
            T0,
        );
        prop_assert_eq!(res, Err(DelegationError::NotAssignee));

        // Observer cannot claim on delegation_board -> AssigneeCannotClaim and 0 charge.
        let res_obs = tasks.create(
            &mut surfaces,
            &registry,
            &creator,
            Some(&mut ledger),
            BOARD,
            draft,
            Assignee::role("observer"),
            T0 + 1,
        );
        prop_assert_eq!(res_obs, Err(DelegationError::AssigneeCannotClaim));

        // Both refused events must carry Quota::zero().
        prop_assert_eq!(tasks.events().len(), 2);
        prop_assert_eq!(tasks.events()[0].charged, Quota::zero());
        prop_assert_eq!(tasks.events()[1].charged, Quota::zero());
    }

    /// `TaskDelegation::owner_release` enforces owner-only authority and `MAX_REASON_BYTES`
    /// bounds on release reasons.
    #[test]
    fn task_delegation_owner_release_reason_bounds(reason_len in 0usize..=(MAX_REASON_BYTES + 32)) {
        let (registry, mut surfaces, mut tasks) = setup_delegation();
        let creator = SurfaceActor::agent(AgentId([1u8; 32]), "participant");
        let claimer = SurfaceActor::agent(AgentId([2u8; 32]), "participant");
        let owner = SurfaceActor::owner("owner");
        let mut l1 = make_ledger(1, "participant", 5);
        let mut l2 = make_ledger(2, "participant", 5);

        let item = match tasks.create(
            &mut surfaces,
            &registry,
            &creator,
            Some(&mut l1),
            BOARD,
            ItemDraft {
                title: "task".to_owned(),
                ..ItemDraft::default()
            },
            Assignee::role("participant"),
            T0,
        ) {
            Ok(id) => id,
            Err(e) => return Err(TestCaseError::fail(format!("create failed: {e:?}"))),
        };
        let claim_res = tasks.claim(
            &mut surfaces,
            &registry,
            &claimer,
            Some(&mut l2),
            BOARD,
            item,
            1,
            T0 + 1,
        );
        prop_assert!(claim_res.is_ok());

        // Non-owner release must fail with NotOwner.
        let non_owner = tasks.owner_release(&mut surfaces, &registry, &creator, BOARD, item, "valid", T0 + 2);
        prop_assert_eq!(non_owner, Err(DelegationError::NotOwner));

        // Owner release with generated ASCII reason tests empty vs > MAX_REASON_BYTES vs valid.
        let reason = "a".repeat(reason_len);
        let rel = tasks.owner_release(&mut surfaces, &registry, &owner, BOARD, item, &reason, T0 + 3);
        if reason_len == 0 || reason_len > MAX_REASON_BYTES {
            prop_assert_eq!(rel, Err(DelegationError::BadReason));
        } else {
            prop_assert!(rel.is_ok());
            if let Some(a) = tasks.assignment(BOARD, item) {
                prop_assert!(a.claimant.is_none());
            }
        }
        // Verify TASK_ACT_CHARGE is non-zero tool_calls=1.
        prop_assert_eq!(TASK_ACT_CHARGE.tool_calls, 1);
    }
}
