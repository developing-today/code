//! Property-based tests for `agent_quota_ledger` and `role_config` invariants.
//!
//! Run tag: 184158z | Refs #4403, Refs #25105.

use id_caps::agent_delegation::{AgentId, MAX_LIFETIME_SECS, MIN_LIFETIME_SECS};
use id_caps::agent_quota_ledger::{AgentQuotaLedger, QuotaLedgerStore};
use id_caps::mcp_policy::Quota;
use id_caps::role_config::{
    QuotaClass, Replenishment, ReviewPolicy, RoleConfigError, RoleDefinition, RoleRegistry,
    starter_roles,
};
use id_caps::world_powers::WorldPowers;
use id_caps::world_scopes::WorldScopes;
use proptest::prelude::*;

fn arb_quota(max_val: u64) -> impl Strategy<Value = Quota> {
    (0u64..=max_val, 0u64..=max_val, 0u64..=max_val).prop_map(|(frames, tool_calls, program_invocations)| {
        Quota {
            frames,
            tool_calls,
            program_invocations,
        }
    })
}

proptest! {
    #[test]
    fn ledger_can_admit_matches_charge_and_refusal_preserves_spend(
        key_byte in any::<u8>(),
        budget in arb_quota(2_000),
        charge_a in arb_quota(1_500),
        charge_b in arb_quota(1_500),
        now in 1_000u64..100_000,
    ) {
        let class = QuotaClass {
            budget,
            replenishment: None,
        };
        let mut ledger = AgentQuotaLedger::open([key_byte; 32], "world.alpha", "participant", class, now);
        prop_assert_eq!(ledger.budget(), budget);
        prop_assert_eq!(ledger.spend_at(now), Quota::zero());

        let expected_a = ledger.can_admit(now, charge_a);
        let before_a = ledger.spend_at(now);
        let res_a = ledger.charge(now, charge_a);
        prop_assert_eq!(res_a.is_ok(), expected_a);
        if res_a.is_err() {
            prop_assert_eq!(ledger.spend_at(now), before_a);
        }

        let expected_b = ledger.can_admit(now, charge_b);
        let before_b = ledger.spend_at(now);
        let res_b = ledger.charge(now, charge_b);
        prop_assert_eq!(res_b.is_ok(), expected_b);
        if res_b.is_err() {
            prop_assert_eq!(ledger.spend_at(now), before_b);
        }
    }

    #[test]
    fn ledger_replenishment_monotonic_and_backward_clock_regains_nothing(
        budget_frames in 10u64..1_000,
        charge_frames in 1u64..1_000,
        every_secs in 1u64..600,
        repl_frames in 1u64..500,
        t0 in 10_000u64..50_000,
        back_delta in 1u64..5_000,
        fwd_ticks in 1u64..10,
    ) {
        let charge_clamped = charge_frames.min(budget_frames);
        let class = QuotaClass {
            budget: Quota {
                frames: budget_frames,
                tool_calls: budget_frames,
                program_invocations: budget_frames,
            },
            replenishment: Some(Replenishment {
                every_secs,
                amount: Quota {
                    frames: repl_frames,
                    tool_calls: repl_frames,
                    program_invocations: repl_frames,
                },
            }),
        };
        let mut ledger = AgentQuotaLedger::open([7u8; 32], "world.repl", "participant", class, t0);
        let charge_q = Quota {
            frames: charge_clamped,
            tool_calls: 0,
            program_invocations: 0,
        };
        prop_assert!(ledger.charge(t0, charge_q).is_ok());
        prop_assert_eq!(ledger.spend_at(t0).frames, charge_clamped);

        // Moving the clock backwards regains nothing.
        let earlier = t0.saturating_sub(back_delta);
        prop_assert_eq!(ledger.spend_at(earlier).frames, charge_clamped);

        // Advancing by fwd_ticks whole periods reduces spend by saturating_mul(repl_frames, fwd_ticks).
        let later = t0.saturating_add(every_secs.saturating_mul(fwd_ticks));
        let expected_after = charge_clamped.saturating_sub(repl_frames.saturating_mul(fwd_ticks));
        prop_assert_eq!(ledger.spend_at(later).frames, expected_after);

        // Reopen preserves outstanding spend while updating role/budget.
        let mut new_class = class;
        new_class.budget.frames = budget_frames.saturating_add(100);
        ledger.reopen("archivist-editor", new_class, t0);
        prop_assert_eq!(ledger.role(), "archivist-editor");
        prop_assert_eq!(ledger.spend_at(t0).frames, charge_clamped);
    }

    #[test]
    fn quota_ledger_store_single_checkout_and_restore_round_trip(
        key_byte in any::<u8>(),
        charge_frames in 1u64..200,
        now in 1_000u64..50_000,
    ) {
        let class = QuotaClass {
            budget: Quota {
                frames: 500,
                tool_calls: 500,
                program_invocations: 500,
            },
            replenishment: None,
        };
        let key = [key_byte; 32];
        let mut store = QuotaLedgerStore::new();
        let Ok(mut ledger) = store.open(key, "world.store", "participant", class, now) else {
            return Err(TestCaseError::fail("first checkout must succeed"));
        };
        prop_assert!(store.is_checked_out(&key, "world.store"));
        // Concurrent second checkout for the same (agent_key, world) is rejected.
        prop_assert!(store.open(key, "world.store", "participant", class, now).is_err());

        prop_assert!(ledger.charge(now, Quota { frames: charge_frames, tool_calls: 0, program_invocations: 0 }).is_ok());
        prop_assert!(store.close(ledger));
        prop_assert!(!store.is_checked_out(&key, "world.store"));

        let saved = store.ledgers();
        let restored = QuotaLedgerStore::restore(saved);
        prop_assert_eq!(
            restored.spend_for_agent(&key, "world.store", now).map(|q| q.frames),
            Some(charge_frames)
        );
    }

    #[test]
    fn role_definition_validation_and_registry_lifecycle(
        min_s in MIN_LIFETIME_SECS..=MAX_LIFETIME_SECS,
        max_s in MIN_LIFETIME_SECS..=MAX_LIFETIME_SECS,
        probe_s in 0u64..=MAX_LIFETIME_SECS.saturating_add(600),
        agent_byte in any::<u8>(),
    ) {
        // All starter roles must validate cleanly.
        for starter in starter_roles() {
            prop_assert!(starter.validate().is_ok());
        }

        let (lo, hi) = if min_s <= max_s { (min_s, max_s) } else { (max_s, min_s) };
        let valid_def = RoleDefinition {
            name: "custom-role".to_owned(),
            ceiling: WorldScopes::GUEST,
            lifetime_min_secs: lo,
            lifetime_max_secs: hi,
            quota_class: QuotaClass {
                budget: Quota { frames: 100, tool_calls: 100, program_invocations: 10 },
                replenishment: Some(Replenishment {
                    every_secs: 60,
                    amount: Quota { frames: 10, tool_calls: 10, program_invocations: 1 },
                }),
            },
            review: ReviewPolicy {
                queue_above_ceiling: false,
                digest_every_refusals: 5,
            },
            powers: WorldPowers::EMPTY,
        };
        prop_assert!(valid_def.validate().is_ok());
        prop_assert_eq!(valid_def.lifetime_within_bounds(probe_s), lo <= probe_s && probe_s <= hi);

        // Zero-period replenishment is rejected by RoleDefinition::validate().
        let mut zero_repl = valid_def.clone();
        zero_repl.quota_class.replenishment = Some(Replenishment {
            every_secs: 0,
            amount: Quota::zero(),
        });
        prop_assert_eq!(zero_repl.validate(), Err(RoleConfigError::BadReplenishment));

        // Empty name is rejected.
        let mut empty_name = valid_def.clone();
        empty_name.name.clear();
        prop_assert_eq!(empty_name.validate(), Err(RoleConfigError::BadName));

        // Inverted lifetime bounds are rejected whenever lo < hi.
        if lo < hi {
            let mut inverted = valid_def.clone();
            inverted.lifetime_min_secs = hi;
            inverted.lifetime_max_secs = lo;
            prop_assert_eq!(inverted.validate(), Err(RoleConfigError::BadLifetimeBounds));
        }

        // Registry upsert -> grant -> duplicate grant rejection -> revoke lifecycle.
        let mut reg = RoleRegistry::new("world.roles");
        let up = reg.upsert("owner", valid_def, 100);
        prop_assert!(up.decision.is_ok());
        prop_assert_eq!(reg.record("custom-role").map(|r| r.version), Some(1));

        let agent = AgentId::from([agent_byte; 32]);
        let g1 = reg.grant("owner", "custom-role", agent, 101);
        prop_assert!(g1.decision.is_ok());
        let g2 = reg.grant("owner", "custom-role", agent, 102);
        prop_assert_eq!(g2.decision, Err(RoleConfigError::AlreadyGranted));
        let rv = reg.revoke("owner", "custom-role", agent, 103);
        prop_assert!(rv.decision.is_ok());
        prop_assert!(reg.list_grants().is_empty());
    }
}
