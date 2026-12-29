#![allow(clippy::unwrap_used, clippy::expect_used)]

//! Cross-module property-based integration tests for `governance`,
//! `owner_review`, and `role_config` (run `20261223-015712z`).

use id_caps::agent_delegation::{AgentId, MAX_LIFETIME_SECS, MIN_LIFETIME_SECS};
use id_caps::governance::GovernanceScopes;
use id_caps::owner_review::{
    ReviewError, ReviewQueue, RoleEdit, WorldReview, refusal_digests, reviewed_roles, short_key,
};
use id_caps::role_config::{
    EVENT_ROLE_CREATE, EVENT_ROLE_EDIT, EVENT_ROLE_GRANT, EVENT_ROLE_REVOKE, QuotaClass,
    Replenishment, ReviewPolicy, RoleConfigError, RoleDefinition, RoleRegistry, starter_roles,
};
use id_caps::world_scopes::WorldScopes;
use proptest::prelude::*;

const GOV_WIRE_NAMES: &[(&str, GovernanceScopes)] = &[
    ("flag", GovernanceScopes::FLAG),
    ("hide", GovernanceScopes::HIDE),
    ("close_report", GovernanceScopes::CLOSE_REPORT),
    ("decide_appeal", GovernanceScopes::DECIDE_APPEAL),
    ("revoke", GovernanceScopes::REVOKE),
    ("admit", GovernanceScopes::ADMIT),
    ("expel", GovernanceScopes::EXPEL),
    ("succeed", GovernanceScopes::SUCCEED),
    ("delegate", GovernanceScopes::DELEGATE),
];

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    /// `GovernanceScopes` bitfield round-trip, rejection of unrecognized bits,
    /// non-amplifying `implied()`, and strict `attenuate()` gate requiring
    /// `DELEGATE` + subset containment.
    #[test]
    fn governance_scopes_lattice_attenuation_and_wire_names(
        raw_a in 0u16..=GovernanceScopes::all_recognized().bits(),
        raw_b in 0u16..=GovernanceScopes::all_recognized().bits(),
        high_bit in 9u32..16u32,
    ) {
        let a = GovernanceScopes::from_bits(raw_a).unwrap();
        let b = GovernanceScopes::from_bits(raw_b).unwrap();

        prop_assert_eq!(a.bits(), raw_a);
        prop_assert_eq!(a.implied(), a);
        prop_assert_eq!(a.union(b).bits(), raw_a | raw_b);
        prop_assert_eq!(a.intersect(b).bits(), raw_a & raw_b);

        // Any bit outside `all_recognized()` must be rejected by `from_bits`.
        let unknown_bits = raw_a | (1u16 << high_bit);
        prop_assert_eq!(GovernanceScopes::from_bits(unknown_bits), None);

        // Attenuation succeeds iff `a` holds DELEGATE and contains `b`.
        let att = a.attenuate(b);
        if a.contains(GovernanceScopes::DELEGATE) && a.contains(b) {
            prop_assert_eq!(att, Some(b));
        } else {
            prop_assert_eq!(att, None);
        }

        // Wire-name round-trip for every bit set in `a`.
        let names: Vec<&str> = GOV_WIRE_NAMES
            .iter()
            .filter(|(_, scope)| a.contains(*scope))
            .map(|(name, _)| *name)
            .collect();
        prop_assert_eq!(GovernanceScopes::from_names(names), Some(a));
        prop_assert_eq!(GovernanceScopes::from_names(["flag", "not_a_real_action"]), None);
    }

    /// `RoleDefinition::validate` and `RoleRegistry` enforce lifetime bounds,
    /// replenishment cadence positivity, monotonic role versions, grant/revoke
    /// uniqueness, and append an audit event for every operation.
    #[test]
    fn role_config_registry_lifecycle_and_validation_invariants(
        role_suffix in "[a-z][a-z0-9_-]{1,12}",
        min_offset in 0u64..=(MAX_LIFETIME_SECS - MIN_LIFETIME_SECS) / 2,
        span in 0u64..=(MAX_LIFETIME_SECS - MIN_LIFETIME_SECS) / 2,
        agent_bytes in any::<[u8; 32]>(),
        replenish_secs in 1u64..3600,
    ) {
        let role_name = format!("role-{role_suffix}");
        let min_secs = MIN_LIFETIME_SECS + min_offset;
        let max_secs = (min_secs + span).min(MAX_LIFETIME_SECS);
        let agent = AgentId(agent_bytes);

        let def = RoleDefinition {
            name: role_name.clone(),
            ceiling: WorldScopes::GUEST,
            lifetime_min_secs: min_secs,
            lifetime_max_secs: max_secs,
            quota_class: QuotaClass {
                budget: Default::default(),
                replenishment: Some(Replenishment {
                    every_secs: replenish_secs,
                    amount: Default::default(),
                }),
            },
            review: ReviewPolicy {
                queue_above_ceiling: true,
                digest_every_refusals: 3,
            },
            powers: Default::default(),
        };

        prop_assert_eq!(def.validate(), Ok(()));
        prop_assert!(def.lifetime_within_bounds(min_secs));
        prop_assert!(def.lifetime_within_bounds(max_secs));
        if min_secs > 0 {
            prop_assert!(!def.lifetime_within_bounds(min_secs - 1));
        }

        // Zero replenishment cadence must fail validation.
        let mut zero_rep = def.clone();
        zero_rep.quota_class.replenishment = Some(Replenishment {
            every_secs: 0,
            amount: Default::default(),
        });
        prop_assert_eq!(zero_rep.validate(), Err(RoleConfigError::BadReplenishment));

        let mut reg = RoleRegistry::new("prop-world");
        let c1 = reg.upsert(def.clone(), "owner", 100);
        prop_assert_eq!(c1.decision, Ok(()));
        prop_assert_eq!(c1.event.kind, EVENT_ROLE_CREATE);
        prop_assert_eq!(reg.record(&role_name).unwrap().version, 1);

        let c2 = reg.upsert(def, "owner", 110);
        prop_assert_eq!(c2.decision, Ok(()));
        prop_assert_eq!(c2.event.kind, EVENT_ROLE_EDIT);
        prop_assert_eq!(reg.record(&role_name).unwrap().version, 2);

        let g1 = reg.grant(&role_name, agent, "owner", 120);
        prop_assert_eq!(g1.decision, Ok(()));
        prop_assert_eq!(g1.event.kind, EVENT_ROLE_GRANT);
        prop_assert_eq!(reg.list_grants().len(), 1);

        let g_dup = reg.grant(&role_name, agent, "owner", 125);
        prop_assert_eq!(g_dup.decision, Err(RoleConfigError::AlreadyGranted));

        let r1 = reg.revoke(&role_name, agent, "owner", 130);
        prop_assert_eq!(r1.decision, Ok(()));
        prop_assert_eq!(r1.event.kind, EVENT_ROLE_REVOKE);
        prop_assert!(reg.list_grants().is_empty());

        let r_missing = reg.revoke(&role_name, agent, "owner", 135);
        prop_assert_eq!(r_missing.decision, Err(RoleConfigError::UnknownGrant));

        // All 6 operations recorded an audit event.
        prop_assert_eq!(reg.events().len(), 6);
    }

    /// `owner_review` deterministic formatting, empty audit review invariants,
    /// `ReviewQueue` unknown-request handling, and `RoleEdit::render` fidelity
    /// across starter roles.
    #[test]
    fn owner_review_queue_key_formatting_and_role_edit_invariants(
        agent_key in any::<[u8; 32]>(),
        ttl in 1u64..86_400,
        req_id in 1u64..10_000,
        now in 1_000u64..2_000_000,
        tool_name in "[a-z]{3,8}\\.[a-z]{3,8}",
        world_name in "[a-z]{3,10}",
    ) {
        let sk = short_key(&agent_key);
        prop_assert!(!sk.is_empty());
        prop_assert!(sk.chars().all(|c| c.is_ascii_hexdigit()));
        prop_assert_eq!(short_key(&agent_key), sk);

        let mut queue = ReviewQueue::new(ttl);
        prop_assert!(queue.pending().is_empty());
        prop_assert!(queue.expire(now).is_empty());
        prop_assert_eq!(
            queue.deny(req_id, "owner", now),
            Err(ReviewError::NotPending { request_id: req_id })
        );

        let review = WorldReview::from_audit(&world_name, std::iter::empty(), 5);
        prop_assert_eq!(&review.world, &world_name);
        prop_assert!(review.agents.is_empty());
        prop_assert!(review.agent(&agent_key).is_none());
        prop_assert!(reviewed_roles(&review).is_empty());
        prop_assert!(!review.render().is_empty());
        prop_assert!(refusal_digests(std::iter::empty(), |_| 1).is_empty());

        let starters = starter_roles();
        prop_assert!(!starters.is_empty());
        let role = &starters[0].name;
        let edits = [
            RoleEdit::AddTool {
                role: role.clone(),
                tool: tool_name.clone(),
            },
            RoleEdit::AddWorld {
                role: role.clone(),
                world: world_name.clone(),
            },
            RoleEdit::AddObjectClass {
                role: role.clone(),
                class: "record".to_owned(),
            },
            RoleEdit::AddProgram {
                role: role.clone(),
                program: "weather".to_owned(),
            },
        ];
        for edit in edits {
            let rendered = edit.render();
            prop_assert!(rendered.contains(role.as_str()));
        }
    }
}
