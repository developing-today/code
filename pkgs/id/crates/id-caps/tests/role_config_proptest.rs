#![allow(clippy::unwrap_used, clippy::expect_used)]

use proptest::prelude::*;

use id_caps::agent_delegation::{AgentId, MAX_LIFETIME_SECS, MIN_LIFETIME_SECS};
use id_caps::mcp_policy::Quota;
use id_caps::role_config::{
    EVENT_ROLE_CREATE, EVENT_ROLE_EDIT, EVENT_ROLE_GRANT, EVENT_ROLE_REVOKE, QuotaClass,
    Replenishment, ReviewPolicy, RoleConfigError, RoleDefinition, RoleRegistry, starter_roles,
};
use id_caps::world_caps::MAX_NAME_BYTES;
use id_caps::world_powers::WorldPowers;
use id_caps::world_scopes::WorldScopes;

fn valid_name_strategy() -> impl Strategy<Value = String> {
    proptest::string::string_regex("[a-z][a-z0-9_-]{0,31}").unwrap()
}

fn quota_strategy() -> impl Strategy<Value = Quota> {
    (0_u64..100_000, 0_u64..100_000, 0_u64..100_000).prop_map(
        |(frames, tool_calls, program_invocations)| Quota {
            frames,
            tool_calls,
            program_invocations,
        },
    )
}

fn valid_role_strategy() -> impl Strategy<Value = RoleDefinition> {
    (
        valid_name_strategy(),
        any::<u32>(),
        any::<u32>(),
        MIN_LIFETIME_SECS..=MAX_LIFETIME_SECS,
        MIN_LIFETIME_SECS..=MAX_LIFETIME_SECS,
        quota_strategy(),
        prop::option::of((1_u64..=86_400, quota_strategy())),
        any::<bool>(),
        0_u64..1_000,
    )
        .prop_map(
            |(
                name,
                scope_raw,
                power_raw,
                t1,
                t2,
                budget,
                repl,
                queue_above_ceiling,
                digest_every_refusals,
            )| {
                let (lifetime_min_secs, lifetime_max_secs) =
                    if t1 <= t2 { (t1, t2) } else { (t2, t1) };
                let ceiling =
                    WorldScopes::from_bits(scope_raw as u8 & WorldScopes::all_recognized().bits())
                        .unwrap();
                let powers =
                    WorldPowers::from_bits(power_raw as u16 & WorldPowers::all_recognized().bits())
                        .unwrap();
                let replenishment =
                    repl.map(|(every_secs, amount)| Replenishment { every_secs, amount });
                RoleDefinition {
                    name,
                    ceiling,
                    lifetime_min_secs,
                    lifetime_max_secs,
                    quota_class: QuotaClass {
                        budget,
                        replenishment,
                    },
                    review: ReviewPolicy {
                        queue_above_ceiling,
                        digest_every_refusals,
                    },
                    powers,
                }
            },
        )
}

proptest! {
    #[test]
    fn valid_role_definition_validates_and_roundtrips_json(def in valid_role_strategy()) {
        prop_assert_eq!(def.validate(), Ok(()));

        let encoded = serde_json::to_string(&def).unwrap();
        let decoded: RoleDefinition = serde_json::from_str(&encoded).unwrap();
        prop_assert_eq!(decoded, def.clone());

        prop_assert!(def.lifetime_within_bounds(def.lifetime_min_secs));
        prop_assert!(def.lifetime_within_bounds(def.lifetime_max_secs));
        if def.lifetime_min_secs > 0 {
            prop_assert!(!def.lifetime_within_bounds(def.lifetime_min_secs - 1));
        }
        if def.lifetime_max_secs < u64::MAX {
            prop_assert!(!def.lifetime_within_bounds(def.lifetime_max_secs + 1));
        }
    }

    #[test]
    fn oversized_or_empty_names_fail_with_bad_name(
        mut def in valid_role_strategy(),
        extra_len in 1_usize..64,
    ) {
        def.name.clear();
        prop_assert_eq!(def.validate(), Err(RoleConfigError::BadName));

        def.name = "a".repeat(MAX_NAME_BYTES.saturating_add(extra_len));
        prop_assert_eq!(def.validate(), Err(RoleConfigError::BadName));
    }

    #[test]
    fn out_of_range_or_inverted_lifetimes_fail_with_bad_lifetime_bounds(
        mut def in valid_role_strategy(),
        delta in 1_u64..10_000,
    ) {
        def.lifetime_min_secs = MIN_LIFETIME_SECS.saturating_sub(delta);
        if def.lifetime_min_secs < MIN_LIFETIME_SECS {
            prop_assert_eq!(def.validate(), Err(RoleConfigError::BadLifetimeBounds));
        }

        def.lifetime_min_secs = MIN_LIFETIME_SECS;
        def.lifetime_max_secs = MAX_LIFETIME_SECS.saturating_add(delta);
        prop_assert_eq!(def.validate(), Err(RoleConfigError::BadLifetimeBounds));

        if MIN_LIFETIME_SECS < MAX_LIFETIME_SECS {
            def.lifetime_min_secs = MAX_LIFETIME_SECS;
            def.lifetime_max_secs = MIN_LIFETIME_SECS;
            prop_assert_eq!(def.validate(), Err(RoleConfigError::BadLifetimeBounds));
        }
    }

    #[test]
    fn zero_replenishment_interval_fails_with_bad_replenishment(
        mut def in valid_role_strategy(),
        amount in quota_strategy(),
    ) {
        def.quota_class.replenishment = Some(Replenishment {
            every_secs: 0,
            amount,
        });
        prop_assert_eq!(def.validate(), Err(RoleConfigError::BadReplenishment));
    }

    #[test]
    fn registry_upsert_versions_monotonically_and_audits_refusals(
        def in valid_role_strategy(),
        edits in 1_u64..8,
        now in 1_u64..2_000_000_000,
    ) {
        let mut reg = RoleRegistry::new("test-world");
        let first = reg.upsert(def.clone(), "owner", now);
        prop_assert_eq!(first.decision, Ok(()));
        prop_assert_eq!(first.event.kind, EVENT_ROLE_CREATE);
        prop_assert_eq!(first.event.outcome, "executed");
        prop_assert_eq!(reg.record(&def.name).unwrap().version, 1);

        let mut bad = def.clone();
        bad.quota_class.replenishment = Some(Replenishment {
            every_secs: 0,
            amount: Quota::zero(),
        });
        let refused = reg.upsert(bad, "owner", now.saturating_add(1));
        prop_assert_eq!(refused.decision, Err(RoleConfigError::BadReplenishment));
        prop_assert_eq!(refused.event.kind, EVENT_ROLE_EDIT);
        prop_assert_eq!(refused.event.outcome, "refused:bad_replenishment");
        prop_assert_eq!(reg.record(&def.name).unwrap().version, 1);

        for step in 0..edits {
            let out = reg.upsert(def.clone(), "owner", now.saturating_add(2).saturating_add(step));
            prop_assert_eq!(out.decision, Ok(()));
            prop_assert_eq!(out.event.kind, EVENT_ROLE_EDIT);
            prop_assert_eq!(reg.record(&def.name).unwrap().version, 2 + step);
        }

        let expected_events = usize::try_from(2 + edits).unwrap();
        prop_assert_eq!(reg.events().len(), expected_events);
    }

    #[test]
    fn registry_grant_and_revoke_lifecycle_invariants(
        def in valid_role_strategy(),
        agent_bytes in any::<[u8; 32]>(),
        now in 1_u64..2_000_000_000,
    ) {
        let agent = AgentId(agent_bytes);
        let mut reg = RoleRegistry::new("grant-world");

        let before = reg.grant(&def.name, agent, "owner", now);
        prop_assert_eq!(before.decision, Err(RoleConfigError::UnknownRole));
        prop_assert_eq!(before.event.kind, EVENT_ROLE_GRANT);

        let created = reg.upsert(def.clone(), "owner", now);
        prop_assert_eq!(created.decision, Ok(()));

        let g1 = reg.grant(&def.name, agent, "owner", now.saturating_add(1));
        prop_assert_eq!(g1.decision, Ok(()));
        prop_assert_eq!(reg.list_grants().len(), 1);

        let g2 = reg.grant(&def.name, agent, "owner", now.saturating_add(2));
        prop_assert_eq!(g2.decision, Err(RoleConfigError::AlreadyGranted));
        prop_assert_eq!(reg.list_grants().len(), 1);

        let r1 = reg.revoke(&def.name, agent, "owner", now.saturating_add(3));
        prop_assert_eq!(r1.decision, Ok(()));
        prop_assert_eq!(r1.event.kind, EVENT_ROLE_REVOKE);
        prop_assert!(reg.list_grants().is_empty());

        let r2 = reg.revoke(&def.name, agent, "owner", now.saturating_add(4));
        prop_assert_eq!(r2.decision, Err(RoleConfigError::UnknownGrant));
        prop_assert_eq!(reg.events().len(), 6);
    }
}

#[test]
fn starter_roles_all_validate_and_install_cleanly() {
    let starters = starter_roles();
    assert!(!starters.is_empty());
    for role in &starters {
        assert_eq!(role.validate(), Ok(()));
    }
    let mut reg = RoleRegistry::new("starter-world");
    let outcomes = reg.install_starters("owner", 1_700_000_000);
    assert_eq!(outcomes.len(), starters.len());
    for outcome in &outcomes {
        assert_eq!(outcome.decision, Ok(()));
        assert_eq!(outcome.event.kind, EVENT_ROLE_CREATE);
    }
    assert_eq!(reg.records().len(), starters.len());
}
