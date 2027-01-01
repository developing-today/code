//! Pass-5 Batch 21 (`224803`) property-based tests for
//! `id_store::use_count_bounds` (`Refs #22349`).
//!
//! Producer-complete and statically audited (`compiled_by_producer: false`).

use id_store::use_count_bounds::{
    CapabilityGrant, HostUseEnforcer, LocalUsePolicy, UseDecision,
};
use proptest::prelude::*;

fn proptest_cfg(default_cases: u32) -> ProptestConfig {
    let cases = std::env::var("PROPTEST_CASES")
        .ok()
        .and_then(|raw| raw.parse::<u32>().ok())
        .filter(|&count| count > 0)
        .unwrap_or(default_cases);
    ProptestConfig::with_cases(cases)
}

fn arb_grant() -> impl Strategy<Value = CapabilityGrant> {
    ("[a-z0-9_-]{1,24}", "[a-z0-9.:_-]{1,24}", "[a-z0-9_-]{1,24}")
        .prop_map(|(grant_id, capability, holder)| CapabilityGrant::new(grant_id, capability, holder))
}

fn arb_policy() -> impl Strategy<Value = LocalUsePolicy> {
    proptest::option::of(0u64..=128).prop_map(|opt| match opt {
        None => LocalUsePolicy::unlimited(),
        Some(limit) => LocalUsePolicy::limited(limit),
    })
}

proptest! {
    #![proptest_config(proptest_cfg(64))]

    #[test]
    fn prop_limited_enforcer_budget_conservation_and_no_denial_drift(
        grant in arb_grant(),
        limit in 0u64..=64,
        calls in 0u64..=96,
    ) {
        let policy = LocalUsePolicy::limited(limit);
        prop_assert!(policy.is_limited());
        prop_assert!(!policy.is_unlimited());

        let mut enforcer = HostUseEnforcer::new(&grant, policy);
        prop_assert_eq!(enforcer.grant_id.as_str(), grant.grant_id.as_str());
        prop_assert_eq!(enforcer.used, 0);

        let mut admitted_count = 0u64;
        let mut denied_count = 0u64;

        for _ in 0..calls {
            let expected_admit = enforcer.used < limit;
            prop_assert_eq!(enforcer.would_admit(), expected_admit);
            prop_assert_eq!(enforcer.is_exhausted(), !expected_admit);
            prop_assert_eq!(enforcer.remaining(), Some(limit.saturating_sub(enforcer.used)));

            let decision = enforcer.record_use();
            if expected_admit {
                admitted_count += 1;
                prop_assert!(decision.is_admitted());
                prop_assert!(!decision.is_denied());
                prop_assert_eq!(
                    decision,
                    UseDecision::Admitted {
                        used: admitted_count,
                        remaining: Some(limit - admitted_count),
                    }
                );
                prop_assert_eq!(enforcer.used, admitted_count);
            } else {
                denied_count += 1;
                prop_assert!(decision.is_denied());
                prop_assert!(!decision.is_admitted());
                prop_assert_eq!(decision, UseDecision::DeniedLocalLimit { limit });
                prop_assert_eq!(enforcer.used, limit);
            }
        }

        let expected_admitted = calls.min(limit);
        prop_assert_eq!(admitted_count, expected_admitted);
        prop_assert_eq!(denied_count, calls - expected_admitted);
        prop_assert_eq!(enforcer.used, expected_admitted);
        prop_assert_eq!(enforcer.remaining(), Some(limit - expected_admitted));
    }

    #[test]
    fn prop_unlimited_saturation_and_monotonic_policy_tightening(
        grant in arb_grant(),
        offset_from_max in 0u64..=3,
        steps in 1u64..=6,
        post_limit in 0u64..=u64::MAX,
    ) {
        let policy = LocalUsePolicy::unlimited();
        prop_assert!(policy.is_unlimited());
        prop_assert!(!policy.is_limited());

        let mut enforcer = HostUseEnforcer::new(&grant, policy);
        enforcer.used = u64::MAX - offset_from_max;

        for _ in 0..steps {
            prop_assert!(enforcer.would_admit());
            prop_assert!(!enforcer.is_exhausted());
            prop_assert_eq!(enforcer.remaining(), None);
            let prev = enforcer.used;
            let decision = enforcer.record_use();
            let expected_used = prev.saturating_add(1);
            prop_assert_eq!(
                decision,
                UseDecision::Admitted {
                    used: expected_used,
                    remaining: None,
                }
            );
            prop_assert_eq!(enforcer.used, expected_used);
        }

        let used_before_switch = enforcer.used;
        enforcer.set_policy(LocalUsePolicy::limited(post_limit));
        prop_assert_eq!(enforcer.used, used_before_switch);

        let next = enforcer.record_use();
        if used_before_switch < post_limit {
            prop_assert!(next.is_admitted());
            prop_assert_eq!(enforcer.used, used_before_switch + 1);
        } else {
            prop_assert_eq!(next, UseDecision::DeniedLocalLimit { limit: post_limit });
            prop_assert_eq!(enforcer.used, used_before_switch);
        }
    }

    #[test]
    fn prop_grant_policy_enforcer_serde_roundtrip_and_deny_unknown_fields(
        grant in arb_grant(),
        policy in arb_policy(),
        used in 0u64..=10_000,
    ) {
        // CapabilityGrant round-trips and carries only protocol fields (no counts/limits).
        let grant_json = match serde_json::to_string(&grant) {
            Ok(s) => s,
            Err(err) => return Err(TestCaseError::fail(format!("grant serialize failed: {err}"))),
        };
        let grant_val: serde_json::Value = match serde_json::from_str(&grant_json) {
            Ok(v) => v,
            Err(err) => return Err(TestCaseError::fail(format!("grant value parse failed: {err}"))),
        };
        let Some(obj) = grant_val.as_object() else {
            return Err(TestCaseError::fail("grant JSON was not an object"));
        };
        prop_assert_eq!(obj.len(), 3);
        prop_assert!(obj.contains_key("grant_id"));
        prop_assert!(obj.contains_key("capability"));
        prop_assert!(obj.contains_key("holder"));

        let decoded_grant: CapabilityGrant = match serde_json::from_str(&grant_json) {
            Ok(g) => g,
            Err(err) => return Err(TestCaseError::fail(format!("grant deserialize failed: {err}"))),
        };
        prop_assert_eq!(decoded_grant, grant.clone());

        // Unknown field injection is rejected on CapabilityGrant.
        let mut grant_extra = obj.clone();
        grant_extra.insert("max_uses".to_owned(), serde_json::json!(5));
        let bad_grant = serde_json::from_value::<CapabilityGrant>(serde_json::Value::Object(grant_extra));
        prop_assert!(bad_grant.is_err());

        // LocalUsePolicy round-trips and rejects unknown fields.
        let policy_json = match serde_json::to_string(&policy) {
            Ok(s) => s,
            Err(err) => return Err(TestCaseError::fail(format!("policy serialize failed: {err}"))),
        };
        let decoded_policy: LocalUsePolicy = match serde_json::from_str(&policy_json) {
            Ok(p) => p,
            Err(err) => return Err(TestCaseError::fail(format!("policy deserialize failed: {err}"))),
        };
        prop_assert_eq!(decoded_policy, policy);

        let bad_policy = serde_json::from_str::<LocalUsePolicy>(r#"{"max_uses":1,"extra":true}"#);
        prop_assert!(bad_policy.is_err());

        // HostUseEnforcer round-trips and rejects unknown fields.
        let mut enforcer = HostUseEnforcer::new(&grant, policy);
        enforcer.used = used;
        let enf_json = match serde_json::to_string(&enforcer) {
            Ok(s) => s,
            Err(err) => return Err(TestCaseError::fail(format!("enforcer serialize failed: {err}"))),
        };
        let decoded_enf: HostUseEnforcer = match serde_json::from_str(&enf_json) {
            Ok(e) => e,
            Err(err) => return Err(TestCaseError::fail(format!("enforcer deserialize failed: {err}"))),
        };
        prop_assert_eq!(decoded_enf, enforcer);

        let bad_enf = serde_json::from_str::<HostUseEnforcer>(
            r#"{"grant_id":"g","policy":{"max_uses":1},"used":0,"unknown_key":1}"#,
        );
        prop_assert!(bad_enf.is_err());
    }

    #[test]
    fn prop_two_hosts_enforcing_same_grant_remain_independent(
        grant in arb_grant(),
        policy_a in arb_policy(),
        policy_b in arb_policy(),
        calls_a in 0u64..=32,
        calls_b in 0u64..=32,
    ) {
        let grant_snapshot = grant.clone();
        let mut host_a = HostUseEnforcer::new(&grant, policy_a);
        let mut host_b = HostUseEnforcer::new(&grant, policy_b);

        for _ in 0..calls_a {
            let _ = host_a.record_use();
        }
        let expected_a = match policy_a.max_uses {
            None => calls_a,
            Some(lim) => calls_a.min(lim),
        };
        prop_assert_eq!(host_a.used, expected_a);
        prop_assert_eq!(host_b.used, 0);

        for _ in 0..calls_b {
            let _ = host_b.record_use();
        }
        let expected_b = match policy_b.max_uses {
            None => calls_b,
            Some(lim) => calls_b.min(lim),
        };
        prop_assert_eq!(host_a.used, expected_a);
        prop_assert_eq!(host_b.used, expected_b);
        prop_assert_eq!(grant, grant_snapshot);
    }
}
