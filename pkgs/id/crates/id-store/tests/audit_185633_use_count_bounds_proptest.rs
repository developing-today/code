//! Property-based audit tests for `id_store::use_count_bounds` (run 185633).
//!
//! Verifies IDEA-0291 protocol-grant wire purity (`deny_unknown_fields`,
//! zero use-count fields), finite local budget admission and non-consuming
//! denials, unlimited saturation at `u64::MAX`, monotonic `used` preservation
//! across `set_policy` transitions, host-local divergence isolation, and
//! predicate bijections.

use id_store::use_count_bounds::{CapabilityGrant, HostUseEnforcer, LocalUsePolicy, UseDecision};
use proptest::prelude::*;

fn policy_strategy() -> impl Strategy<Value = LocalUsePolicy> {
    prop_oneof![
        Just(LocalUsePolicy::unlimited()),
        (0u64..=32).prop_map(LocalUsePolicy::limited),
        Just(LocalUsePolicy::limited(u64::MAX)),
    ]
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn capability_grant_json_roundtrip_and_strict_no_use_count_fields(
        grant_id in "[a-z0-9_-]{1,16}",
        capability in "[a-z.]{1,20}",
        holder in "[a-z0-9_-]{1,16}",
        injected_key in prop_oneof![
            Just("use_count"),
            Just("used"),
            Just("max_uses"),
            Just("limit"),
            Just("bound"),
        ],
    ) {
        let grant = CapabilityGrant::new(grant_id, capability, holder);
        let Ok(json_value) = serde_json::to_value(&grant) else {
            return Err(TestCaseError::fail("CapabilityGrant serialization failed"));
        };
        let Some(obj) = json_value.as_object() else {
            return Err(TestCaseError::fail("serialized CapabilityGrant must be JSON object"));
        };
        prop_assert_eq!(obj.len(), 3);
        prop_assert!(obj.contains_key("grant_id"));
        prop_assert!(obj.contains_key("capability"));
        prop_assert!(obj.contains_key("holder"));
        prop_assert!(!obj.contains_key(injected_key));

        let Ok(decoded) = serde_json::from_value::<CapabilityGrant>(json_value.clone()) else {
            return Err(TestCaseError::fail("CapabilityGrant roundtrip failed"));
        };
        prop_assert_eq!(decoded, grant);

        // Injecting any unknown use-count field must fail under #[serde(deny_unknown_fields)].
        let mut tampered = obj.clone();
        tampered.insert(injected_key.to_owned(), serde_json::json!(1u64));
        let tampered_res = serde_json::from_value::<CapabilityGrant>(serde_json::Value::Object(tampered));
        prop_assert!(tampered_res.is_err());
    }

    #[test]
    fn limited_policy_exact_budget_and_denial_non_consumption(
        limit in 0u64..=48,
        extra_denials in 0usize..=12,
    ) {
        let grant = CapabilityGrant::new("grant-1", "storage.write", "alice");
        let mut enforcer = HostUseEnforcer::new(&grant, LocalUsePolicy::limited(limit));
        prop_assert_eq!(enforcer.grant_id.as_str(), "grant-1");
        prop_assert_eq!(enforcer.used, 0);

        for step in 1..=limit {
            prop_assert!(enforcer.would_admit());
            prop_assert!(!enforcer.is_exhausted());
            prop_assert_eq!(enforcer.remaining(), Some(limit - (step - 1)));

            let decision = enforcer.record_use();
            prop_assert!(decision.is_admitted());
            prop_assert!(!decision.is_denied());
            prop_assert_eq!(
                decision,
                UseDecision::Admitted {
                    used: step,
                    remaining: Some(limit - step),
                }
            );
            prop_assert_eq!(enforcer.used, step);
        }

        // Budget exhausted: every extra use is denied without mutating `used`.
        for _ in 0..extra_denials {
            prop_assert!(!enforcer.would_admit());
            prop_assert!(enforcer.is_exhausted());
            prop_assert_eq!(enforcer.remaining(), Some(0));

            let decision = enforcer.record_use();
            prop_assert!(!decision.is_admitted());
            prop_assert!(decision.is_denied());
            prop_assert_eq!(decision, UseDecision::DeniedLocalLimit { limit });
            prop_assert_eq!(enforcer.used, limit);
        }
    }

    #[test]
    fn unlimited_policy_always_admits_and_saturates_at_u64_max(
        offset in 0u64..=8,
        steps in 1usize..=16,
    ) {
        let grant = CapabilityGrant::new("grant-unlim", "read", "bob");
        let mut enforcer = HostUseEnforcer::new(&grant, LocalUsePolicy::unlimited());
        enforcer.used = u64::MAX - offset;

        for _ in 0..steps {
            let expected_next = enforcer.used.saturating_add(1);
            prop_assert!(enforcer.would_admit());
            prop_assert!(!enforcer.is_exhausted());
            prop_assert_eq!(enforcer.remaining(), None);

            let decision = enforcer.record_use();
            prop_assert_eq!(
                decision,
                UseDecision::Admitted {
                    used: expected_next,
                    remaining: None,
                }
            );
            prop_assert_eq!(enforcer.used, expected_next);
        }
        let steps_u64 = u64::try_from(steps).unwrap_or(u64::MAX);
        prop_assert_eq!(enforcer.used, (u64::MAX - offset).saturating_add(steps_u64));
    }

    #[test]
    fn set_policy_preserves_monotonic_used_across_transitions(
        initial_policy in policy_strategy(),
        ops in prop::collection::vec(
            prop_oneof![
                Just(None),
                policy_strategy().prop_map(Some),
            ],
            1..=32,
        ),
    ) {
        let grant = CapabilityGrant::new("grant-trans", "net.relay", "carol");
        let mut enforcer = HostUseEnforcer::new(&grant, initial_policy);

        for op in ops {
            let prev_used = enforcer.used;
            match op {
                None => {
                    let will_admit = enforcer.would_admit();
                    let decision = enforcer.record_use();
                    prop_assert_eq!(decision.is_admitted(), will_admit);
                    prop_assert_eq!(decision.is_denied(), !will_admit);
                    if will_admit {
                        prop_assert_eq!(enforcer.used, prev_used.saturating_add(1));
                    } else {
                        prop_assert_eq!(enforcer.used, prev_used);
                    }
                }
                Some(new_policy) => {
                    enforcer.set_policy(new_policy);
                    prop_assert_eq!(enforcer.used, prev_used);
                    prop_assert_eq!(enforcer.policy, new_policy);
                }
            }
            prop_assert!(enforcer.used >= prev_used);
            prop_assert_eq!(enforcer.is_exhausted(), !enforcer.would_admit());
            let expected_rem = enforcer
                .policy
                .max_uses
                .map(|limit| limit.saturating_sub(enforcer.used));
            prop_assert_eq!(enforcer.remaining(), expected_rem);
        }
    }

    #[test]
    fn independent_hosts_diverge_locally_without_mutating_protocol_grant(
        policy_a in policy_strategy(),
        policy_b in policy_strategy(),
        uses_a in 0usize..=16,
        uses_b in 0usize..=16,
    ) {
        let grant = CapabilityGrant::new("grant-shared", "blob.put", "dave");
        let Ok(before_json) = serde_json::to_string(&grant) else {
            return Err(TestCaseError::fail("grant serialize failed"));
        };

        let mut host_a = HostUseEnforcer::new(&grant, policy_a);
        let mut host_b = HostUseEnforcer::new(&grant, policy_b);

        for _ in 0..uses_a {
            let _ = host_a.record_use();
        }
        for _ in 0..uses_b {
            let _ = host_b.record_use();
        }

        let Ok(after_json) = serde_json::to_string(&grant) else {
            return Err(TestCaseError::fail("grant re-serialize failed"));
        };
        prop_assert_eq!(before_json, after_json);

        // Both enforcers roundtrip cleanly and reject unknown fields.
        let Ok(enc_a) = serde_json::to_value(&host_a) else {
            return Err(TestCaseError::fail("host_a serialize failed"));
        };
        let Ok(dec_a) = serde_json::from_value::<HostUseEnforcer>(enc_a.clone()) else {
            return Err(TestCaseError::fail("host_a roundtrip failed"));
        };
        prop_assert_eq!(dec_a, host_a);

        let Ok(enc_b) = serde_json::to_value(&host_b) else {
            return Err(TestCaseError::fail("host_b serialize failed"));
        };
        let Ok(dec_b) = serde_json::from_value::<HostUseEnforcer>(enc_b) else {
            return Err(TestCaseError::fail("host_b roundtrip failed"));
        };
        prop_assert_eq!(dec_b, host_b);

        if let Some(mut obj) = enc_a.as_object().cloned() {
            obj.insert("unexpected_field".to_owned(), serde_json::json!(true));
            prop_assert!(
                serde_json::from_value::<HostUseEnforcer>(serde_json::Value::Object(obj)).is_err()
            );
        }
    }

    #[test]
    fn local_use_policy_predicate_bijection(max_uses in any::<Option<u64>>()) {
        let policy = match max_uses {
            None => LocalUsePolicy::unlimited(),
            Some(limit) => LocalUsePolicy::limited(limit),
        };
        prop_assert_eq!(policy.max_uses, max_uses);
        prop_assert_eq!(policy.is_unlimited(), max_uses.is_none());
        prop_assert_eq!(policy.is_limited(), max_uses.is_some());
        prop_assert_eq!(policy.is_unlimited(), !policy.is_limited());
    }
}
