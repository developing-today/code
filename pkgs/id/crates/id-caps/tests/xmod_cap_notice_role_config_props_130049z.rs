//! Cross-module property-based tests for `cap_notice` and `role_config`.
//!
//! Producer telemetry:
//! - Active model: Gemini (the executing runtime exposes only the generic name `Gemini`)
//! - Run timestamp (UTC): 2026-12-27T13:00:49Z
//! - Run timestamp (America/Chicago): 2026-12-27T07:00:49-06:00
//! - Randomization seed: Gemini|2026-12-27T13:00:49Z|2026-12-27T07:00:49-06:00

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeSet;

use id_caps::agent_delegation::{AgentId, MAX_LIFETIME_SECS, MIN_LIFETIME_SECS};
use id_caps::cap_class::CLASS_UNKNOWN;
use id_caps::cap_diff::{compare, message_set};
use id_caps::cap_notice::{
    GRANT_ON_USE_HONESTY_LINE, NoticeChoice, apply_choice, honesty_line_for_policy,
    notice_for_diff, uncomputable_notice,
};
use id_caps::mcp_policy::Quota;
use id_caps::role_config::{
    EVENT_ROLE_CREATE, EVENT_ROLE_EDIT, EVENT_ROLE_GRANT, EVENT_ROLE_REVOKE, QuotaClass,
    ROLE_CONFIG_SCHEMA_VERSION, Replenishment, ReviewPolicy, RoleConfigError, RoleDefinition,
    RoleRegistry, starter_roles,
};
use id_caps::world_caps::PROVIDER_REGISTRY;
use id_caps::world_powers::WorldPowers;
use id_caps::world_scopes::WorldScopes;
use proptest::prelude::*;

fn catalog_cap_names() -> Vec<String> {
    PROVIDER_REGISTRY
        .entries()
        .iter()
        .map(|entry| entry.name.to_owned())
        .collect()
}

fn cap_set_strategy() -> impl Strategy<Value = BTreeSet<String>> {
    let names = catalog_cap_names();
    let len = names.len();
    prop::collection::btree_set(0usize..len, 0..=8)
        .prop_map(move |indices| indices.into_iter().map(|i| names[i].clone()).collect())
}

fn policy_strategy() -> impl Strategy<Value = String> {
    prop_oneof![
        Just("deny".to_owned()),
        Just("grant-on-use".to_owned()),
        "[a-z-]{3,12}",
    ]
}

proptest! {
    #[test]
    fn notice_prompt_and_deniable_invariants_match_cap_diff(
        baseline_caps in cap_set_strategy(),
        declared_caps in cap_set_strategy(),
        optional_caps in cap_set_strategy(),
        policy in policy_strategy(),
    ) {
        let baseline_msgs = message_set(&PROVIDER_REGISTRY, &baseline_caps, &BTreeSet::new());
        let new_msgs = message_set(&PROVIDER_REGISTRY, &declared_caps, &optional_caps);
        let diff = compare(&baseline_msgs, &new_msgs);

        let notice = notice_for_diff(
            "world-alpha",
            &PROVIDER_REGISTRY,
            &declared_caps,
            &optional_caps,
            &BTreeSet::new(),
            &diff,
            &[],
            &policy,
        );

        prop_assert_eq!(notice.should_prompt(), diff.triggers());
        prop_assert_eq!(notice.grant_on_use, honesty_line_for_policy(&policy).is_some());
        if policy == "grant-on-use" {
            prop_assert_eq!(honesty_line_for_policy(&policy), Some(GRANT_ON_USE_HONESTY_LINE));
        }
        prop_assert!(!notice.uncomputable);
        prop_assert!(notice.fetch_source_lines().is_empty());

        for line in &notice.client_side {
            prop_assert!(line.deniable);
        }
        for line in &notice.server_side {
            prop_assert!(!line.deniable);
        }

        let expected_deniable: BTreeSet<&str> = notice
            .client_side
            .iter()
            .map(|l| l.class.as_str())
            .collect();
        prop_assert_eq!(notice.deniable_classes(), expected_deniable);

        let new_owned: BTreeSet<String> = new_msgs.iter().map(|s| (*s).to_owned()).collect();
        let dont = apply_choice(NoticeChoice::DontConnect, &notice, &new_owned, &BTreeSet::new());
        prop_assert!(!dont.connects);
        prop_assert_eq!(dont.remembered, None);
        prop_assert!(!dont.load_bearing_refusal);

        let once = apply_choice(NoticeChoice::ConnectOnce, &notice, &new_owned, &BTreeSet::new());
        prop_assert!(once.connects);
        prop_assert_eq!(once.remembered, None);
        prop_assert!(!once.load_bearing_refusal);

        let remember = apply_choice(
            NoticeChoice::ConnectAndRemember,
            &notice,
            &new_owned,
            &notice.deniable_classes(),
        );
        prop_assert!(remember.connects);
        prop_assert!(!remember.load_bearing_refusal);
        let remembered = remember.remembered.unwrap();
        for denied in notice.deniable_classes() {
            prop_assert!(!remembered.contains(denied));
        }
    }

    #[test]
    fn uncomputable_notice_fails_closed_on_unknown_denial(
        world_name in "[a-z0-9_-]{1,16}",
        policy in policy_strategy(),
    ) {
        let notice = uncomputable_notice(&world_name, &policy);
        prop_assert!(notice.uncomputable);
        prop_assert!(notice.should_prompt());
        prop_assert!(notice.deniable_classes().contains(CLASS_UNKNOWN));

        let mut denied = BTreeSet::new();
        denied.insert(CLASS_UNKNOWN);
        let new_set: BTreeSet<String> = [CLASS_UNKNOWN.to_owned()].into_iter().collect();
        let applied = apply_choice(NoticeChoice::ConnectAndRemember, &notice, &new_set, &denied);
        prop_assert!(!applied.connects);
        prop_assert_eq!(applied.remembered, None);
        prop_assert!(applied.load_bearing_refusal);
    }

    #[test]
    fn role_registry_upsert_grant_revoke_audit_completeness(
        role_name in "[a-z][a-z0-9_-]{1,15}",
        min_offset in 0u64..=3_600u64,
        span in 0u64..=3_600u64,
        agent_byte in any::<u8>(),
        now in 1_700_000_000u64..=1_800_000_000u64,
    ) {
        prop_assert_eq!(ROLE_CONFIG_SCHEMA_VERSION, 1);
        let lifetime_min = MIN_LIFETIME_SECS.saturating_add(min_offset).min(MAX_LIFETIME_SECS);
        let lifetime_max = lifetime_min.saturating_add(span).min(MAX_LIFETIME_SECS);

        let mut def = RoleDefinition {
            name: role_name.clone(),
            ceiling: WorldScopes::JOIN.union(WorldScopes::HISTORY),
            lifetime_min_secs: lifetime_min,
            lifetime_max_secs: lifetime_max,
            quota_class: QuotaClass {
                budget: Quota {
                    frames: 100,
                    tool_calls: 50,
                    program_invocations: 10,
                },
                replenishment: Some(Replenishment {
                    every_secs: 60,
                    amount: Quota {
                        frames: 10,
                        tool_calls: 5,
                        program_invocations: 1,
                    },
                }),
            },
            review: ReviewPolicy {
                queue_above_ceiling: true,
                digest_every_refusals: 5,
            },
            powers: WorldPowers::empty(),
        };

        prop_assert_eq!(def.validate(), Ok(()));
        prop_assert!(def.lifetime_within_bounds(lifetime_min));
        prop_assert!(def.lifetime_within_bounds(lifetime_max));

        let mut registry = RoleRegistry::new("world-beta");
        let created = registry.upsert(def.clone(), "owner", now);
        prop_assert_eq!(created.decision, Ok(()));
        prop_assert_eq!(created.event.kind, EVENT_ROLE_CREATE);
        prop_assert_eq!(registry.record(&role_name).unwrap().version, 1);

        // Edit bumps version to 2.
        def.review.queue_above_ceiling = false;
        let edited = registry.upsert(def.clone(), "owner", now + 1);
        prop_assert_eq!(edited.decision, Ok(()));
        prop_assert_eq!(edited.event.kind, EVENT_ROLE_EDIT);
        prop_assert_eq!(registry.record(&role_name).unwrap().version, 2);

        // Invalid replenishment (every_secs == 0) is refused without bumping version.
        let mut bad = def;
        bad.quota_class.replenishment = Some(Replenishment {
            every_secs: 0,
            amount: Quota::default(),
        });
        let refused = registry.upsert(bad, "owner", now + 2);
        prop_assert_eq!(refused.decision, Err(RoleConfigError::BadReplenishment));
        prop_assert_eq!(registry.record(&role_name).unwrap().version, 2);

        // Grant -> duplicate grant refused -> revoke -> repeat revoke refused.
        let agent = AgentId([agent_byte; 32]);
        let g1 = registry.grant(&role_name, agent, "owner", now + 3);
        prop_assert_eq!(g1.decision, Ok(()));
        prop_assert_eq!(g1.event.kind, EVENT_ROLE_GRANT);
        prop_assert_eq!(registry.list_grants().len(), 1);

        let g2 = registry.grant(&role_name, agent, "owner", now + 4);
        prop_assert_eq!(g2.decision, Err(RoleConfigError::AlreadyGranted));

        let r1 = registry.revoke(&role_name, agent, "owner", now + 5);
        prop_assert_eq!(r1.decision, Ok(()));
        prop_assert_eq!(r1.event.kind, EVENT_ROLE_REVOKE);
        prop_assert!(registry.list_grants().is_empty());

        let r2 = registry.revoke(&role_name, agent, "owner", now + 6);
        prop_assert_eq!(r2.decision, Err(RoleConfigError::UnknownGrant));

        // Every operation (including all 3 refusals) produced exactly one audit event.
        prop_assert_eq!(registry.events().len(), 7);
    }

    #[test]
    fn starter_roles_validate_and_install_cleanly(
        world_name in "[a-z][a-z0-9_-]{1,15}",
        now in 1_700_000_000u64..=1_800_000_000u64,
    ) {
        let starters = starter_roles();
        prop_assert!(!starters.is_empty());
        for role in &starters {
            prop_assert_eq!(role.validate(), Ok(()));
        }
        let mut registry = RoleRegistry::new(&world_name);
        let outcomes = registry.install_starters("owner", now);
        prop_assert_eq!(outcomes.len(), starters.len());
        prop_assert!(outcomes.iter().all(|o| o.decision.is_ok()));
        prop_assert_eq!(registry.world(), world_name.as_str());
        prop_assert_eq!(registry.records().len(), starters.len());
    }
}
