//! Property-based tests for `admission_lock` and `role_config` invariants.
//!
//! Run `095740z` (`Refs #4403`, `Refs #25105`).

use std::collections::BTreeSet;

use id_caps::admission_lock::{
    AdmissionFacts, LockError, LockExpr, MAX_LOCK_DEPTH, NoLocks, Verb, decode_key_hex, evaluate,
    scope_by_name, validate_lock,
};
use id_caps::agent_delegation::{AgentId, MAX_LIFETIME_SECS, MIN_LIFETIME_SECS};
use id_caps::mcp_policy::Quota;
use id_caps::role_config::{
    QuotaClass, Replenishment, ReviewPolicy, RoleConfigError, RoleDefinition, RoleRegistry,
    starter_roles,
};
use id_caps::world_powers::WorldPowers;
use id_caps::world_scopes::WorldScopes;
use proptest::prelude::*;

fn hex_of_32(bytes: &[u8; 32]) -> String {
    let mut out = String::with_capacity(64);
    for b in bytes {
        use std::fmt::Write as _;
        let _ = write!(out, "{b:02x}");
    }
    out
}

proptest! {
    #[test]
    fn admission_lock_verb_key_and_validation_invariants(
        key_bytes in prop::array::uniform32(any::<u8>()),
        bad_suffix in "[g-z]{1,8}",
        extra_depth in 1usize..4,
    ) {
        for verb in Verb::ALL {
            prop_assert_eq!(Verb::from_name(verb.name()), Some(verb));
            prop_assert!(scope_by_name(verb.scope().names().next().unwrap_or("")).is_some() || !verb.name().is_empty());
        }
        prop_assert_eq!(Verb::from_name("not-a-verb"), None);

        let valid_hex = hex_of_32(&key_bytes);
        prop_assert_eq!(decode_key_hex(&valid_hex), Some(key_bytes));
        prop_assert_eq!(decode_key_hex(&format!("{valid_hex}{bad_suffix}")), None);
        prop_assert_eq!(decode_key_hex(&bad_suffix), None);

        // Negating a presented fact (Scope) is always rejected.
        let negated_scope = LockExpr::Not(Box::new(LockExpr::Scope("join".to_owned())));
        prop_assert_eq!(
            validate_lock(&negated_scope),
            Err(LockError::NegatedPresentedFact)
        );

        // Nesting deeper than MAX_LOCK_DEPTH is always rejected as TooDeep.
        let mut deep = LockExpr::Const(true);
        for _ in 0..(MAX_LOCK_DEPTH + extra_depth) {
            deep = LockExpr::AllOf(vec![deep]);
        }
        prop_assert_eq!(validate_lock(&deep), Err(LockError::TooDeep));
    }

    #[test]
    fn admission_lock_boolean_evaluation_laws(
        has_role_a in any::<bool>(),
        has_tag_b in any::<bool>(),
        agent_byte in 1u8..250,
    ) {
        let mut roles = BTreeSet::new();
        if has_role_a {
            roles.insert("builder".to_owned());
        }
        let mut tags = BTreeSet::new();
        if has_tag_b {
            tags.insert("verified".to_owned());
        }
        let facts = AdmissionFacts {
            agent: [agent_byte; 32],
            keys: BTreeSet::new(),
            roles,
            tags,
            members: BTreeSet::new(),
            scopes: Some(WorldScopes::JOIN),
        };

        // Empty AllOf admits; empty AnyOf denies.
        prop_assert!(evaluate(&LockExpr::AllOf(Vec::new()), &facts, &NoLocks).admitted);
        prop_assert!(!evaluate(&LockExpr::AnyOf(Vec::new()), &facts, &NoLocks).admitted);

        let role_expr = LockExpr::Role("builder".to_owned());
        let tag_expr = LockExpr::Tag("verified".to_owned());
        prop_assert!(validate_lock(&role_expr).is_ok());
        prop_assert!(validate_lock(&tag_expr).is_ok());

        let r_res = evaluate(&role_expr, &facts, &NoLocks).admitted;
        let t_res = evaluate(&tag_expr, &facts, &NoLocks).admitted;
        prop_assert_eq!(r_res, has_role_a);
        prop_assert_eq!(t_res, has_tag_b);

        let both = LockExpr::AllOf(vec![role_expr.clone(), tag_expr.clone()]);
        let either = LockExpr::AnyOf(vec![role_expr.clone(), tag_expr.clone()]);
        let not_role = LockExpr::Not(Box::new(role_expr));

        prop_assert_eq!(evaluate(&both, &facts, &NoLocks).admitted, has_role_a && has_tag_b);
        prop_assert_eq!(evaluate(&either, &facts, &NoLocks).admitted, has_role_a || has_tag_b);
        prop_assert_eq!(evaluate(&not_role, &facts, &NoLocks).admitted, !has_role_a);
    }

    #[test]
    fn role_config_validation_and_registry_lifecycle(
        agent_byte in 1u8..250,
        min_offset in 0u64..100,
        span in 0u64..500,
        cadence in 1u64..3_600,
    ) {
        let now = 1_800_000_000u64;
        let world = "world-095740z";
        let owner = "owner-095740z";

        let starters = starter_roles();
        prop_assert!(!starters.is_empty());
        for def in &starters {
            prop_assert!(def.validate().is_ok());
        }

        let mut registry = RoleRegistry::new(world);
        let outcomes = registry.install_starters(owner, now);
        prop_assert_eq!(outcomes.len(), starters.len());
        for o in &outcomes {
            prop_assert!(o.decision.is_ok());
        }

        let lo = MIN_LIFETIME_SECS.saturating_add(min_offset).min(MAX_LIFETIME_SECS);
        let hi = lo.saturating_add(span).min(MAX_LIFETIME_SECS);
        let custom = RoleDefinition {
            name: "auditor".to_owned(),
            ceiling: WorldScopes::JOIN,
            lifetime_min_secs: lo,
            lifetime_max_secs: hi,
            quota_class: QuotaClass {
                budget: Quota {
                    frames: 10,
                    tool_calls: 20,
                    program_invocations: 5,
                },
                replenishment: Some(Replenishment {
                    every_secs: cadence,
                    amount: Quota {
                        frames: 1,
                        tool_calls: 1,
                        program_invocations: 1,
                    },
                }),
            },
            review: ReviewPolicy {
                queue_above_ceiling: false,
                digest_every_refusals: 0,
            },
            powers: WorldPowers::default(),
        };
        prop_assert!(custom.validate().is_ok());
        prop_assert!(custom.lifetime_within_bounds(lo));
        prop_assert!(custom.lifetime_within_bounds(hi));

        // Empty name is refused as BadName.
        let mut bad_name = custom.clone();
        bad_name.name = String::new();
        prop_assert_eq!(bad_name.validate(), Err(RoleConfigError::BadName));

        // Zero replenishment cadence is refused as BadReplenishment.
        let mut bad_repl = custom.clone();
        if let Some(ref mut r) = bad_repl.quota_class.replenishment {
            r.every_secs = 0;
        }
        prop_assert_eq!(bad_repl.validate(), Err(RoleConfigError::BadReplenishment));

        // Upsert creates version 1, second upsert advances to version 2.
        let up1 = registry.upsert(custom.clone(), owner, now + 1);
        prop_assert!(up1.decision.is_ok());
        prop_assert_eq!(registry.record("auditor").map(|r| r.version), Some(1));

        let up2 = registry.upsert(custom, owner, now + 2);
        prop_assert!(up2.decision.is_ok());
        prop_assert_eq!(registry.record("auditor").map(|r| r.version), Some(2));

        // Grant -> duplicate grant refused -> revoke -> repeat revoke refused.
        let agent = AgentId([agent_byte; 32]);
        prop_assert!(registry.grant("auditor", agent, owner, now + 3).decision.is_ok());
        prop_assert_eq!(
            registry.grant("auditor", agent, owner, now + 4).decision,
            Err(RoleConfigError::AlreadyGranted)
        );
        prop_assert_eq!(
            registry.grant("no-such-role", agent, owner, now + 5).decision,
            Err(RoleConfigError::UnknownRole)
        );
        prop_assert!(registry.revoke("auditor", agent, owner, now + 6).decision.is_ok());
        prop_assert_eq!(
            registry.revoke("auditor", agent, owner, now + 7).decision,
            Err(RoleConfigError::UnknownGrant)
        );
    }
}
