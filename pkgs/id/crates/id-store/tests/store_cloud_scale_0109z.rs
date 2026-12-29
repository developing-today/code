//! Cloud-scale quota enforcement and dynamic policy transition tests for `id-store`.
//! Refs #5855, #5781.

use id_store::use_count_bounds::{CapabilityGrant, HostUseEnforcer, LocalUsePolicy, UseDecision};

#[test]
fn zero_limit_policy_denies_immediately_and_policy_raise_resumes_admission() {
    let grant = CapabilityGrant::new("grant-zero-0109z", "blob.put", "actor-scale-a");
    let zero_policy = LocalUsePolicy::limited(0);
    assert!(zero_policy.is_limited());
    assert!(!zero_policy.is_unlimited());

    let mut enforcer = HostUseEnforcer::new(&grant, zero_policy);
    assert_eq!(enforcer.grant_id, "grant-zero-0109z");
    assert!(enforcer.is_exhausted());
    assert!(!enforcer.would_admit());
    assert_eq!(enforcer.remaining(), Some(0));

    let denied = enforcer.record_use();
    assert!(denied.is_denied());
    assert!(!denied.is_admitted());
    assert_eq!(denied, UseDecision::DeniedLocalLimit { limit: 0 });
    assert_eq!(enforcer.used, 0);

    // Raising the local limit unlocks admissions monotonically from the current count.
    enforcer.set_policy(LocalUsePolicy::limited(2));
    assert!(enforcer.would_admit());
    assert!(!enforcer.is_exhausted());
    assert_eq!(enforcer.remaining(), Some(2));

    assert_eq!(
        enforcer.record_use(),
        UseDecision::Admitted {
            used: 1,
            remaining: Some(1)
        }
    );
    assert_eq!(
        enforcer.record_use(),
        UseDecision::Admitted {
            used: 2,
            remaining: Some(0)
        }
    );
    assert!(enforcer.is_exhausted());
    assert_eq!(
        enforcer.record_use(),
        UseDecision::DeniedLocalLimit { limit: 2 }
    );
    assert_eq!(enforcer.used, 2);
}

#[test]
fn multi_grant_enforcers_isolate_quotas_and_unlimited_policy_restores_headroom() {
    let grant_a = CapabilityGrant::new("grant-a-0109z", "blob.put", "tenant-alpha");
    let grant_b = CapabilityGrant::new("grant-b-0109z", "sync.read", "tenant-beta");

    let mut enforcer_a = HostUseEnforcer::new(&grant_a, LocalUsePolicy::limited(3));
    let mut enforcer_b = HostUseEnforcer::new(&grant_b, LocalUsePolicy::limited(1));

    assert_eq!(
        enforcer_a.record_use(),
        UseDecision::Admitted {
            used: 1,
            remaining: Some(2)
        }
    );
    assert_eq!(
        enforcer_a.record_use(),
        UseDecision::Admitted {
            used: 2,
            remaining: Some(1)
        }
    );
    assert_eq!(
        enforcer_b.record_use(),
        UseDecision::Admitted {
            used: 1,
            remaining: Some(0)
        }
    );
    assert!(enforcer_b.is_exhausted());
    assert!(enforcer_a.would_admit());

    // Tightening policy below already-used count denies immediately without losing count.
    enforcer_a.set_policy(LocalUsePolicy::limited(1));
    assert!(enforcer_a.is_exhausted());
    assert_eq!(enforcer_a.remaining(), Some(0));
    assert_eq!(
        enforcer_a.record_use(),
        UseDecision::DeniedLocalLimit { limit: 1 }
    );
    assert_eq!(enforcer_a.used, 2);

    // Switching back to unlimited restores admission while preserving monotonic `used`.
    enforcer_a.set_policy(LocalUsePolicy::unlimited());
    assert!(!enforcer_a.is_exhausted());
    assert!(enforcer_a.would_admit());
    assert_eq!(enforcer_a.remaining(), None);
    assert_eq!(
        enforcer_a.record_use(),
        UseDecision::Admitted {
            used: 3,
            remaining: None
        }
    );
    assert_eq!(enforcer_b.used, 1);
}
