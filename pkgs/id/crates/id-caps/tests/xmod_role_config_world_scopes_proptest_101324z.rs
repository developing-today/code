//! Cross-module property-based tests for `role_config` x `world_scopes`
//! (`id-caps` audit run `2026-12-26T10:13:24Z`).
//!
//! Verifies [`id_caps::role_config::RoleDefinition`] validation,
//! [`id_caps::role_config::RoleRegistry`] versioning/grant/revoke audit
//! completeness, and [`id_caps::world_scopes::WorldScopes`] bit/name/attenuation
//! algebraic invariants.

use id_caps::agent_delegation::{AgentId, MAX_LIFETIME_SECS, MIN_LIFETIME_SECS};
use id_caps::mcp_policy::Quota;
use id_caps::role_config::{
    EVENT_ROLE_CREATE, EVENT_ROLE_EDIT, EVENT_ROLE_GRANT, EVENT_ROLE_REVOKE, QuotaClass,
    Replenishment, ReviewPolicy, RoleConfigError, RoleDefinition, RoleRegistry, starter_roles,
};
use id_caps::world_powers::WorldPowers;
use id_caps::world_scopes::WorldScopes;
use proptest::prelude::*;

fn arb_valid_scopes() -> impl Strategy<Value = WorldScopes> {
    let mask = WorldScopes::all_recognized().bits();
    (0u8..=mask).prop_filter_map("valid recognized scope bits", WorldScopes::from_bits)
}

fn make_def(name: String, ceiling: WorldScopes, min_s: u64, max_s: u64) -> RoleDefinition {
    RoleDefinition {
        name,
        ceiling,
        lifetime_min_secs: min_s,
        lifetime_max_secs: max_s,
        quota_class: QuotaClass {
            budget: Quota {
                frames: 1_000,
                tool_calls: 500,
                program_invocations: 50,
            },
            replenishment: Some(Replenishment {
                every_secs: 60,
                amount: Quota {
                    frames: 100,
                    tool_calls: 50,
                    program_invocations: 5,
                },
            }),
        },
        review: ReviewPolicy {
            queue_above_ceiling: false,
            digest_every_refusals: 5,
        },
        powers: WorldPowers::EMPTY,
    }
}

proptest! {
    #[test]
    fn role_definition_validation_and_lifetime_bounds_match_world_scopes(
        name in "[a-z][a-z0-9_-]{0,20}",
        ceiling in arb_valid_scopes(),
        a in MIN_LIFETIME_SECS..=MAX_LIFETIME_SECS,
        b in MIN_LIFETIME_SECS..=MAX_LIFETIME_SECS,
        probe in 0u64..=(MAX_LIFETIME_SECS + 1_000),
    ) {
        let (min_s, max_s) = if a <= b { (a, b) } else { (b, a) };
        let def = make_def(name, ceiling, min_s, max_s);
        prop_assert_eq!(def.validate(), Ok(()));
        prop_assert_eq!(def.lifetime_within_bounds(probe), min_s <= probe && probe <= max_s);

        // Inverted bounds must fail closed with BadLifetimeBounds when min > max.
        if min_s < max_s {
            let mut bad = def.clone();
            bad.lifetime_min_secs = max_s;
            bad.lifetime_max_secs = min_s;
            prop_assert_eq!(bad.validate(), Err(RoleConfigError::BadLifetimeBounds));
        }

        // Zero replenishment cadence must fail closed with BadReplenishment.
        let mut zero_rep = def;
        zero_rep.quota_class.replenishment = Some(Replenishment {
            every_secs: 0,
            amount: Quota::default(),
        });
        prop_assert_eq!(zero_rep.validate(), Err(RoleConfigError::BadReplenishment));
    }

    #[test]
    fn role_registry_upsert_versions_and_audits_every_attempt(
        role_name in "[a-z][a-z0-9_-]{0,16}",
        ceilings in prop::collection::vec(arb_valid_scopes(), 1..8),
        now in 1_000u64..100_000u64,
    ) {
        let mut reg = RoleRegistry::new("test-world");
        let mut expected_events = 0usize;

        for (idx, ceiling) in ceilings.iter().copied().enumerate() {
            let def = make_def(role_name.clone(), ceiling, MIN_LIFETIME_SECS, MAX_LIFETIME_SECS);
            let out = reg.upsert(def, "owner", now + (idx as u64));
            expected_events += 1;
            prop_assert_eq!(out.decision, Ok(()));
            prop_assert_eq!(out.event.outcome.as_str(), "executed");
            prop_assert_eq!(
                out.event.kind,
                if idx == 0 { EVENT_ROLE_CREATE } else { EVENT_ROLE_EDIT }
            );
            let Some(rec) = reg.record(&role_name) else {
                return Err(TestCaseError::fail("upserted role must exist"));
            };
            prop_assert_eq!(rec.version, (idx as u64) + 1);
            prop_assert_eq!(rec.definition.ceiling, ceiling);
        }

        // Refused upsert (empty name) must still append an audit event without changing version.
        let bad = make_def(String::new(), WorldScopes::JOIN, MIN_LIFETIME_SECS, MAX_LIFETIME_SECS);
        let refused = reg.upsert(bad, "owner", now + 99);
        expected_events += 1;
        prop_assert_eq!(refused.decision, Err(RoleConfigError::BadName));
        prop_assert_eq!(refused.event.outcome.as_str(), "refused:bad_name");
        prop_assert_eq!(reg.events().len(), expected_events);
    }

    #[test]
    fn role_registry_grant_revoke_cycle_and_starter_ceilings(
        agent_byte in any::<u8>(),
        now in 1_000u64..50_000u64,
    ) {
        let mut reg = RoleRegistry::new("world-alpha");
        let starter_outcomes = reg.install_starters("owner", now);
        prop_assert_eq!(starter_outcomes.len(), starter_roles().len());
        for outcome in &starter_outcomes {
            prop_assert_eq!(outcome.decision, Ok(()));
        }

        let agent = AgentId([agent_byte; 32]);
        let g1 = reg.grant("observer", agent, "owner", now + 1);
        prop_assert_eq!(g1.decision, Ok(()));
        prop_assert_eq!(g1.event.kind, EVENT_ROLE_GRANT);
        prop_assert_eq!(reg.list_grants().len(), 1);

        // Duplicate grant fails with AlreadyGranted.
        let g2 = reg.grant("observer", agent, "owner", now + 2);
        prop_assert_eq!(g2.decision, Err(RoleConfigError::AlreadyGranted));
        prop_assert_eq!(reg.list_grants().len(), 1);

        // Revoke removes the grant; second revoke fails with UnknownGrant.
        let r1 = reg.revoke("observer", agent, "owner", now + 3);
        prop_assert_eq!(r1.decision, Ok(()));
        prop_assert_eq!(r1.event.kind, EVENT_ROLE_REVOKE);
        prop_assert!(reg.list_grants().is_empty());

        let r2 = reg.revoke("observer", agent, "owner", now + 4);
        prop_assert_eq!(r2.decision, Err(RoleConfigError::UnknownGrant));

        // Unknown role grant fails with UnknownRole.
        let unk = reg.grant("nonexistent-role", agent, "owner", now + 5);
        prop_assert_eq!(unk.decision, Err(RoleConfigError::UnknownRole));
    }

    #[test]
    fn world_scopes_attenuation_and_wire_names_round_trip(
        holder in arb_valid_scopes(),
        requested in arb_valid_scopes(),
        raw_bits in any::<u8>(),
    ) {
        // Unrecognized bits always fail closed in from_bits.
        let recognized_mask = WorldScopes::all_recognized().bits();
        prop_assert_eq!(
            WorldScopes::from_bits(raw_bits).is_some(),
            (raw_bits & !recognized_mask) == 0
        );

        // Attenuation succeeds iff DELEGATE held, JOIN requested, and holder.implied() >= requested.
        let expected_ok = holder.contains(WorldScopes::DELEGATE)
            && requested.contains(WorldScopes::JOIN)
            && holder.implied().contains(requested);
        prop_assert_eq!(holder.attenuate(requested), expected_ok.then_some(requested));

        // Implication is idempotent and CHAT implies HISTORY.
        prop_assert_eq!(holder.implied().implied(), holder.implied());
        if holder.contains(WorldScopes::CHAT) {
            prop_assert!(holder.implied().contains(WorldScopes::HISTORY));
            prop_assert!(holder.reads_chat());
        }

        // Wire name round-trip over NAMED table.
        let names: Vec<&str> = WorldScopes::NAMED
            .iter()
            .filter_map(|(name, bit)| holder.contains(*bit).then_some(*name))
            .collect();
        prop_assert_eq!(WorldScopes::from_names(names), Some(holder));
    }
}
