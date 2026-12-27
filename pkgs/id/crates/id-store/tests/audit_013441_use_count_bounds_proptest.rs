#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

//! Property-based tests for [`id_store::use_count_bounds`] (audit run `013441`, Refs #4405, #20785).

use id_store::use_count_bounds::{CapabilityGrant, HostUseEnforcer, LocalUsePolicy, UseDecision};
use proptest::prelude::*;

fn token() -> impl Strategy<Value = String> {
    "[a-z0-9._-]{1,24}"
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn prop_grant_json_carries_no_use_count_state_and_rejects_unknown_fields(
        grant_id in token(),
        capability in token(),
        holder in token(),
    ) {
        let grant = CapabilityGrant::new(grant_id.clone(), capability.clone(), holder.clone());
        let value = serde_json::to_value(&grant).unwrap();
        let obj = value.as_object().unwrap();

        prop_assert_eq!(obj.len(), 3);
        prop_assert_eq!(obj.get("grant_id").and_then(|v| v.as_str()), Some(grant_id.as_str()));
        prop_assert_eq!(obj.get("capability").and_then(|v| v.as_str()), Some(capability.as_str()));
        prop_assert_eq!(obj.get("holder").and_then(|v| v.as_str()), Some(holder.as_str()));

        let roundtripped: CapabilityGrant = serde_json::from_value(value.clone()).unwrap();
        prop_assert_eq!(roundtripped, grant);

        // Unknown use-count field must be refused by deny_unknown_fields.
        let mut extended = value;
        extended
            .as_object_mut()
            .unwrap()
            .insert("max_uses".to_owned(), serde_json::json!(5));
        prop_assert!(serde_json::from_value::<CapabilityGrant>(extended).is_err());
    }

    #[test]
    fn prop_limited_policy_admits_exact_budget_and_denies_without_consuming(
        limit in 0u64..40u64,
        calls in 0usize..60usize,
    ) {
        let grant = CapabilityGrant::new("g-lim", "cap.write", "holder-a");
        let policy = LocalUsePolicy::limited(limit);
        prop_assert!(policy.is_limited());
        prop_assert!(!policy.is_unlimited());

        let mut enforcer = HostUseEnforcer::new(&grant, policy);
        prop_assert_eq!(enforcer.used, 0);
        prop_assert_eq!(enforcer.remaining(), Some(limit));

        let mut admitted = 0u64;
        let mut denied = 0u64;
        for _ in 0..calls {
            let expected_admit = enforcer.would_admit();
            prop_assert_eq!(expected_admit, !enforcer.is_exhausted());

            let decision = enforcer.record_use();
            if expected_admit {
                admitted += 1;
                prop_assert!(decision.is_admitted());
                prop_assert!(!decision.is_denied());
                prop_assert_eq!(
                    decision,
                    UseDecision::Admitted {
                        used: admitted,
                        remaining: Some(limit - admitted),
                    }
                );
            } else {
                denied += 1;
                prop_assert!(decision.is_denied());
                prop_assert!(!decision.is_admitted());
                prop_assert_eq!(decision, UseDecision::DeniedLocalLimit { limit });
            }
            prop_assert_eq!(enforcer.used, admitted);
            prop_assert_eq!(enforcer.remaining(), Some(limit.saturating_sub(admitted)));
        }

        let expected_admitted = (calls as u64).min(limit);
        prop_assert_eq!(admitted, expected_admitted);
        prop_assert_eq!(denied, (calls as u64).saturating_sub(limit));

        // JSON round-trip of HostUseEnforcer preserves state.
        let encoded = serde_json::to_string(&enforcer).unwrap();
        let decoded: HostUseEnforcer = serde_json::from_str(&encoded).unwrap();
        prop_assert_eq!(decoded, enforcer);
    }

    #[test]
    fn prop_unlimited_saturates_and_preserves_count_across_policy_change(
        offset in 0u64..4u64,
        steps in 1usize..8usize,
        new_limit in 0u64..100u64,
    ) {
        let grant = CapabilityGrant::new("g-unlim", "cap.read", "holder-b");
        let policy = LocalUsePolicy::unlimited();
        prop_assert!(policy.is_unlimited());
        prop_assert!(!policy.is_limited());

        let mut enforcer = HostUseEnforcer::new(&grant, policy);
        enforcer.used = u64::MAX - offset;

        for _ in 0..steps {
            prop_assert!(enforcer.would_admit());
            prop_assert!(!enforcer.is_exhausted());
            prop_assert_eq!(enforcer.remaining(), None);
            let decision = enforcer.record_use();
            prop_assert!(matches!(
                decision,
                UseDecision::Admitted { remaining: None, .. }
            ), "expected Admitted with remaining None under unlimited policy");
        }

        let expected_used = (u64::MAX - offset).saturating_add(steps as u64);
        prop_assert_eq!(enforcer.used, expected_used);

        // Switching to a finite policy preserves the monotonic used counter.
        enforcer.set_policy(LocalUsePolicy::limited(new_limit));
        prop_assert_eq!(enforcer.used, expected_used);
        prop_assert!(!enforcer.would_admit());
        prop_assert_eq!(
            enforcer.record_use(),
            UseDecision::DeniedLocalLimit { limit: new_limit }
        );
    }

    #[test]
    fn prop_two_hosts_diverge_independently_for_same_grant(
        limit_a in 0u64..20u64,
        limit_b in 0u64..20u64,
        uses_a in 0usize..25usize,
        uses_b in 0usize..25usize,
    ) {
        let grant = CapabilityGrant::new("shared-grant", "cap.sync", "bob");
        let mut host_a = HostUseEnforcer::new(&grant, LocalUsePolicy::limited(limit_a));
        let mut host_b = HostUseEnforcer::new(&grant, LocalUsePolicy::limited(limit_b));

        for _ in 0..uses_a {
            let _ = host_a.record_use();
        }
        for _ in 0..uses_b {
            let _ = host_b.record_use();
        }

        prop_assert_eq!(host_a.used, (uses_a as u64).min(limit_a));
        prop_assert_eq!(host_b.used, (uses_b as u64).min(limit_b));
        prop_assert_eq!(&host_a.grant_id, &grant.grant_id);
        prop_assert_eq!(&host_b.grant_id, &grant.grant_id);
    }
}
