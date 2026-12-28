//! Property-based audit tests for `id_store::use_count_bounds` (IDEA-0291, #22349).
//!
//! Validates protocol grant serialization boundaries (`deny_unknown_fields`,
//! absence of use-count keys), local policy predicates, finite budget
//! conservation, `u64::MAX` saturation under unlimited policies, dynamic
//! policy transitions preserving monotonic counts, and host-local isolation.

use id_store::use_count_bounds::{
    CapabilityGrant, HostUseEnforcer, LocalUsePolicy, UseDecision,
};
use proptest::prelude::*;

#[derive(Clone, Copy, Debug)]
enum EnforcerOp {
    RecordUse,
    SetUnlimited,
    SetLimited(u64),
}

fn arb_identifier() -> impl Strategy<Value = String> {
    "[a-zA-Z0-9._:/-]{0,48}"
}

fn arb_enforcer_op() -> impl Strategy<Value = EnforcerOp> {
    prop_oneof![
        4 => Just(EnforcerOp::RecordUse),
        1 => Just(EnforcerOp::SetUnlimited),
        2 => (0u64..=32u64).prop_map(EnforcerOp::SetLimited),
        1 => Just(EnforcerOp::SetLimited(u64::MAX)),
    ]
}

proptest! {
    #[test]
    fn capability_grant_json_roundtrip_and_deny_unknown_fields(
        grant_id in ".*",
        capability in ".*",
        holder in ".*",
    ) {
        let grant = CapabilityGrant::new(grant_id.clone(), capability.clone(), holder.clone());
        prop_assert_eq!(&grant.grant_id, &grant_id);
        prop_assert_eq!(&grant.capability, &capability);
        prop_assert_eq!(&grant.holder, &holder);

        let encoded = serde_json::to_string(&grant)
            .map_err(|err| TestCaseError::fail(format!("serialize CapabilityGrant: {err}")))?;
        let decoded: CapabilityGrant = serde_json::from_str(&encoded)
            .map_err(|err| TestCaseError::fail(format!("deserialize CapabilityGrant: {err}")))?;
        prop_assert_eq!(&decoded, &grant);

        let value: serde_json::Value = serde_json::from_str(&encoded)
            .map_err(|err| TestCaseError::fail(format!("parse JSON value: {err}")))?;
        let obj = value
            .as_object()
            .ok_or_else(|| TestCaseError::fail("CapabilityGrant must serialize as JSON object"))?;
        prop_assert_eq!(obj.len(), 3);
        for forbidden_key in ["use_count", "uses", "bound", "limit", "max_uses"] {
            prop_assert!(!obj.contains_key(forbidden_key));
        }

        let mut tampered = obj.clone();
        tampered.insert(String::from("max_uses"), serde_json::json!(5u64));
        let tampered_json = serde_json::to_string(&serde_json::Value::Object(tampered))
            .map_err(|err| TestCaseError::fail(format!("serialize tampered grant: {err}")))?;
        let rejected = serde_json::from_str::<CapabilityGrant>(&tampered_json);
        prop_assert!(rejected.is_err());
    }

    #[test]
    fn local_use_policy_predicates_and_json_roundtrip(max_uses in proptest::option::of(any::<u64>())) {
        let policy = match max_uses {
            None => LocalUsePolicy::unlimited(),
            Some(limit) => LocalUsePolicy::limited(limit),
        };
        prop_assert_eq!(policy.max_uses, max_uses);
        prop_assert_eq!(policy.is_unlimited(), max_uses.is_none());
        prop_assert_eq!(policy.is_limited(), max_uses.is_some());
        prop_assert_ne!(policy.is_unlimited(), policy.is_limited());

        let encoded = serde_json::to_string(&policy)
            .map_err(|err| TestCaseError::fail(format!("serialize LocalUsePolicy: {err}")))?;
        let decoded: LocalUsePolicy = serde_json::from_str(&encoded)
            .map_err(|err| TestCaseError::fail(format!("deserialize LocalUsePolicy: {err}")))?;
        prop_assert_eq!(decoded, policy);

        let extra_json = r#"{"max_uses":1,"unexpected_field":true}"#;
        prop_assert!(serde_json::from_str::<LocalUsePolicy>(extra_json).is_err());
    }

    #[test]
    fn finite_enforcer_budget_conservation_and_denial_idempotence(
        grant_id in arb_identifier(),
        limit in 0u64..=64u64,
        attempts in 0usize..=128usize,
    ) {
        let grant = CapabilityGrant::new(grant_id.clone(), "storage.write", "actor-a");
        let mut enforcer = HostUseEnforcer::new(&grant, LocalUsePolicy::limited(limit));

        prop_assert_eq!(&enforcer.grant_id, &grant_id);
        prop_assert_eq!(enforcer.used, 0);
        prop_assert_eq!(enforcer.remaining(), Some(limit));
        prop_assert_eq!(enforcer.would_admit(), limit > 0);
        prop_assert_eq!(enforcer.is_exhausted(), limit == 0);

        let mut admitted_count: u64 = 0;
        let mut denied_count: u64 = 0;

        for _ in 0..attempts {
            let expected_admit = enforcer.used < limit;
            prop_assert_eq!(enforcer.would_admit(), expected_admit);
            prop_assert_eq!(enforcer.is_exhausted(), !expected_admit);

            let prev_used = enforcer.used;
            let decision = enforcer.record_use();

            if expected_admit {
                admitted_count += 1;
                prop_assert!(decision.is_admitted());
                prop_assert!(!decision.is_denied());
                let expected_used = prev_used + 1;
                let expected_rem = limit - expected_used;
                prop_assert_eq!(
                    decision,
                    UseDecision::Admitted {
                        used: expected_used,
                        remaining: Some(expected_rem),
                    }
                );
                prop_assert_eq!(enforcer.used, expected_used);
                prop_assert_eq!(enforcer.remaining(), Some(expected_rem));
            } else {
                denied_count += 1;
                prop_assert!(decision.is_denied());
                prop_assert!(!decision.is_admitted());
                prop_assert_eq!(decision, UseDecision::DeniedLocalLimit { limit });
                prop_assert_eq!(enforcer.used, prev_used);
                prop_assert_eq!(enforcer.remaining(), Some(0));
            }
        }

        let attempts_u64 = u64::try_from(attempts).unwrap_or(u64::MAX);
        let expected_admitted = attempts_u64.min(limit);
        prop_assert_eq!(admitted_count, expected_admitted);
        prop_assert_eq!(denied_count, attempts_u64.saturating_sub(expected_admitted));
        prop_assert_eq!(enforcer.used, expected_admitted);
    }

    #[test]
    fn unlimited_enforcer_saturates_at_u64_max_without_panicking(
        offset in 0u64..=16u64,
        extra_calls in 1usize..=24usize,
        later_limit in any::<u64>(),
    ) {
        let grant = CapabilityGrant::new("grant-sat", "storage.read", "actor-sat");
        let mut enforcer = HostUseEnforcer::new(&grant, LocalUsePolicy::unlimited());
        enforcer.used = u64::MAX.saturating_sub(offset);

        for _ in 0..extra_calls {
            prop_assert!(enforcer.would_admit());
            prop_assert!(!enforcer.is_exhausted());
            prop_assert_eq!(enforcer.remaining(), None);

            let prev = enforcer.used;
            let decision = enforcer.record_use();
            let expected = prev.saturating_add(1);
            prop_assert!(decision.is_admitted());
            prop_assert_eq!(
                decision,
                UseDecision::Admitted {
                    used: expected,
                    remaining: None,
                }
            );
            prop_assert_eq!(enforcer.used, expected);
        }

        let count_before_switch = enforcer.used;
        enforcer.set_policy(LocalUsePolicy::limited(later_limit));
        prop_assert_eq!(enforcer.used, count_before_switch);
        prop_assert_eq!(enforcer.remaining(), Some(later_limit.saturating_sub(count_before_switch)));
        prop_assert_eq!(enforcer.would_admit(), count_before_switch < later_limit);
        prop_assert_eq!(enforcer.is_exhausted(), count_before_switch >= later_limit);

        let after_switch = enforcer.record_use();
        if count_before_switch < later_limit {
            prop_assert!(after_switch.is_admitted());
            prop_assert_eq!(enforcer.used, count_before_switch.saturating_add(1));
        } else {
            prop_assert_eq!(after_switch, UseDecision::DeniedLocalLimit { limit: later_limit });
            prop_assert_eq!(enforcer.used, count_before_switch);
        }
    }

    #[test]
    fn dynamic_policy_transitions_preserve_monotonic_used_counter(
        ops in prop::collection::vec(arb_enforcer_op(), 0..=80),
    ) {
        let grant = CapabilityGrant::new("grant-dyn", "note.edit", "actor-dyn");
        let mut enforcer = HostUseEnforcer::new(&grant, LocalUsePolicy::unlimited());

        for op in ops {
            let prev_used = enforcer.used;
            match op {
                EnforcerOp::RecordUse => {
                    let was_admittable = enforcer.would_admit();
                    let decision = enforcer.record_use();
                    prop_assert_eq!(decision.is_admitted(), was_admittable);
                    prop_assert_eq!(decision.is_denied(), !was_admittable);
                }
                EnforcerOp::SetUnlimited => {
                    enforcer.set_policy(LocalUsePolicy::unlimited());
                    prop_assert!(enforcer.policy.is_unlimited());
                    prop_assert_eq!(enforcer.used, prev_used);
                }
                EnforcerOp::SetLimited(limit) => {
                    enforcer.set_policy(LocalUsePolicy::limited(limit));
                    prop_assert!(enforcer.policy.is_limited());
                    prop_assert_eq!(enforcer.used, prev_used);
                }
            }

            prop_assert!(enforcer.used >= prev_used);
            prop_assert_eq!(enforcer.would_admit(), !enforcer.is_exhausted());
            let expected_rem = enforcer
                .policy
                .max_uses
                .map(|limit| limit.saturating_sub(enforcer.used));
            prop_assert_eq!(enforcer.remaining(), expected_rem);
        }

        let encoded = serde_json::to_string(&enforcer)
            .map_err(|err| TestCaseError::fail(format!("serialize HostUseEnforcer: {err}")))?;
        let mut restored: HostUseEnforcer = serde_json::from_str(&encoded)
            .map_err(|err| TestCaseError::fail(format!("deserialize HostUseEnforcer: {err}")))?;
        prop_assert_eq!(&restored, &enforcer);
        prop_assert_eq!(restored.record_use(), enforcer.record_use());
        prop_assert_eq!(&restored, &enforcer);
    }

    #[test]
    fn independent_hosts_diverge_locally_without_mutating_shared_grant(
        grant_id in arb_identifier(),
        limit_a in proptest::option::of(0u64..=32u64),
        limit_b in proptest::option::of(0u64..=32u64),
        uses_a in 0usize..=40usize,
        uses_b in 0usize..=40usize,
    ) {
        let grant = CapabilityGrant::new(grant_id, "sync.pull", "actor-shared");
        let snapshot = grant.clone();

        let policy_a = limit_a.map_or_else(LocalUsePolicy::unlimited, LocalUsePolicy::limited);
        let policy_b = limit_b.map_or_else(LocalUsePolicy::unlimited, LocalUsePolicy::limited);

        let mut host_a = HostUseEnforcer::new(&grant, policy_a);
        let mut host_b = HostUseEnforcer::new(&grant, policy_b);

        for _ in 0..uses_a {
            let _ = host_a.record_use();
        }
        for _ in 0..uses_b {
            let _ = host_b.record_use();
        }

        let expected_a = match limit_a {
            None => u64::try_from(uses_a).unwrap_or(u64::MAX),
            Some(limit) => u64::try_from(uses_a).unwrap_or(u64::MAX).min(limit),
        };
        let expected_b = match limit_b {
            None => u64::try_from(uses_b).unwrap_or(u64::MAX),
            Some(limit) => u64::try_from(uses_b).unwrap_or(u64::MAX).min(limit),
        };

        prop_assert_eq!(host_a.used, expected_a);
        prop_assert_eq!(host_b.used, expected_b);
        prop_assert_eq!(&grant, &snapshot);
    }
}
