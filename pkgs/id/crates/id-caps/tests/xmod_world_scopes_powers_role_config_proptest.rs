//! Cross-module property-based invariants across `world_scopes`,
//! `world_powers`, and `role_config`.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_caps::agent_delegation::{AgentId, MAX_LIFETIME_SECS, MIN_LIFETIME_SECS};
use id_caps::mcp_policy::Quota;
use id_caps::role_config::{
    EVENT_ROLE_CREATE, EVENT_ROLE_EDIT, EVENT_ROLE_GRANT, EVENT_ROLE_REVOKE, QuotaClass,
    Replenishment, ReviewPolicy, RoleConfigError, RoleDefinition, RoleRegistry, starter_roles,
};
use id_caps::world_powers::{MUTED_TAG, WorldPowers, power_to_change_tag};
use id_caps::world_scopes::WorldScopes;
use proptest::prelude::*;

fn arb_scopes() -> impl Strategy<Value = WorldScopes> {
    let max_bits = WorldScopes::all_recognized().bits();
    (0u8..=max_bits).prop_map(move |b| {
        WorldScopes::from_bits(b & max_bits).expect("masked bits must be recognized")
    })
}

fn arb_powers() -> impl Strategy<Value = WorldPowers> {
    let max_bits = WorldPowers::all_recognized().bits();
    (0u16..=max_bits).prop_map(move |b| {
        WorldPowers::from_bits(b & max_bits).expect("masked bits must be recognized")
    })
}

proptest! {
    #[test]
    fn world_scopes_attenuation_and_effective_powers_monotonicity(
        s1 in arb_scopes(),
        s2 in arb_scopes(),
        p1 in arb_powers(),
        p2 in arb_powers(),
    ) {
        let union_s = s1.union(s2);
        let inter_s = s1.intersect(s2);
        prop_assert!(union_s.contains(s1));
        prop_assert!(union_s.contains(s2));
        prop_assert!(s1.contains(inter_s));
        prop_assert!(s2.contains(inter_s));

        // Current contract: attenuation is delegation-only — holder
        // carries DELEGATE, request carries JOIN, implied covers it.
        prop_assert_eq!(
            s1.attenuate(s2).is_some(),
            s1.contains(WorldScopes::DELEGATE)
                && s2.contains(WorldScopes::JOIN)
                && s1.implied().contains(s2)
        );

        let eff = WorldPowers::effective(s1, p1);
        prop_assert!(eff.contains(WorldPowers::implied_by(s1)));
        prop_assert!(eff.contains(p1));

        let eff_wider = WorldPowers::effective(union_s, p1.union(p2));
        prop_assert!(eff_wider.contains(eff));
    }

    #[test]
    fn world_powers_bits_and_names_roundtrip_and_tag_authority(
        powers in arb_powers(),
        extra_high in 1u16..=0x7fu16,
        tag in "[a-z0-9_-]{1,16}",
    ) {
        prop_assert_eq!(WorldPowers::from_bits(powers.bits()), Some(powers));
        let names: Vec<&str> = powers.names().collect();
        prop_assert_eq!(WorldPowers::from_names(names), Some(powers));

        let invalid_bits = (extra_high << 9) | powers.bits();
        prop_assert_eq!(WorldPowers::from_bits(invalid_bits), None);

        let required = power_to_change_tag(&tag);
        if tag == MUTED_TAG {
            prop_assert_eq!(required, WorldPowers::MUTE);
        } else {
            prop_assert_eq!(required, WorldPowers::TAG);
        }
    }

    #[test]
    fn role_definition_validation_and_lifetime_bounds_invariants(
        ceiling in arb_scopes(),
        powers in arb_powers(),
        lo in MIN_LIFETIME_SECS..=MAX_LIFETIME_SECS,
        hi in MIN_LIFETIME_SECS..=MAX_LIFETIME_SECS,
        probe in 0u64..=(MAX_LIFETIME_SECS + 1_000),
        every_secs in 0u64..=3_600u64,
    ) {
        let (min_s, max_s) = if lo <= hi { (lo, hi) } else { (hi, lo) };
        let def = RoleDefinition {
            name: "custom-role".to_owned(),
            ceiling,
            lifetime_min_secs: min_s,
            lifetime_max_secs: max_s,
            quota_class: QuotaClass {
                budget: Quota {
                    frames: 100,
                    tool_calls: 50,
                    program_invocations: 10,
                },
                replenishment: if every_secs > 0 {
                    Some(Replenishment {
                        every_secs,
                        amount: Quota::zero(),
                    })
                } else {
                    None
                },
            },
            review: ReviewPolicy {
                queue_above_ceiling: true,
                digest_every_refusals: 5,
            },
            powers,
        };
        prop_assert!(def.validate().is_ok());
        prop_assert_eq!(
            def.lifetime_within_bounds(probe),
            probe >= min_s && probe <= max_s
        );

        let mut bad_replenish = def.clone();
        bad_replenish.quota_class.replenishment = Some(Replenishment {
            every_secs: 0,
            amount: Quota::zero(),
        });
        prop_assert_eq!(bad_replenish.validate(), Err(RoleConfigError::BadReplenishment));

        if min_s < max_s {
            let mut inverted = def;
            inverted.lifetime_min_secs = max_s;
            inverted.lifetime_max_secs = min_s;
            prop_assert_eq!(inverted.validate(), Err(RoleConfigError::BadLifetimeBounds));
        }
    }

    #[test]
    fn role_registry_upsert_grant_revoke_audit_invariants(
        ceiling in arb_scopes(),
        powers in arb_powers(),
        agent_bytes in any::<[u8; 32]>(),
        now in 1u64..=1_000_000u64,
    ) {
        let mut reg = RoleRegistry::new("world-alpha");
        let agent = AgentId(agent_bytes);

        let def = RoleDefinition {
            name: "steward".to_owned(),
            ceiling,
            lifetime_min_secs: MIN_LIFETIME_SECS,
            lifetime_max_secs: MAX_LIFETIME_SECS,
            quota_class: QuotaClass {
                budget: Quota::zero(),
                replenishment: None,
            },
            review: ReviewPolicy {
                queue_above_ceiling: false,
                digest_every_refusals: 0,
            },
            powers,
        };

        let c1 = reg.upsert(def.clone(), "owner", now);
        prop_assert!(c1.decision.is_ok());
        prop_assert_eq!(c1.event.kind, EVENT_ROLE_CREATE);
        prop_assert_eq!(reg.record("steward").map(|r| r.version), Some(1));

        let c2 = reg.upsert(def, "owner", now + 1);
        prop_assert!(c2.decision.is_ok());
        prop_assert_eq!(c2.event.kind, EVENT_ROLE_EDIT);
        prop_assert_eq!(reg.record("steward").map(|r| r.version), Some(2));

        let g1 = reg.grant("steward", agent, "owner", now + 2);
        prop_assert!(g1.decision.is_ok());
        prop_assert_eq!(g1.event.kind, EVENT_ROLE_GRANT);
        prop_assert_eq!(reg.list_grants().len(), 1);

        let g_dup = reg.grant("steward", agent, "owner", now + 3);
        prop_assert_eq!(g_dup.decision, Err(RoleConfigError::AlreadyGranted));

        let g_unk = reg.grant("missing-role", agent, "owner", now + 4);
        prop_assert_eq!(g_unk.decision, Err(RoleConfigError::UnknownRole));

        let r1 = reg.revoke("steward", agent, "owner", now + 5);
        prop_assert!(r1.decision.is_ok());
        prop_assert_eq!(r1.event.kind, EVENT_ROLE_REVOKE);
        prop_assert!(reg.list_grants().is_empty());

        let r_dup = reg.revoke("steward", agent, "owner", now + 6);
        prop_assert_eq!(r_dup.decision, Err(RoleConfigError::UnknownGrant));

        prop_assert_eq!(reg.events().len(), 7);
    }
}

#[test]
fn starter_roles_validate_and_install_cleanly() {
    let starters = starter_roles();
    assert!(!starters.is_empty());
    for role in &starters {
        assert!(role.validate().is_ok());
    }
    let mut reg = RoleRegistry::new("world-starters");
    let outcomes = reg.install_starters("owner", 100);
    assert_eq!(outcomes.len(), starters.len());
    assert!(outcomes.iter().all(|o| o.decision.is_ok()));
}
