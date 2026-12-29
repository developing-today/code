//! Integration tests for `id-store` partition-safe local capability use-count enforcement.

use id_store::use_count_bounds::{CapabilityGrant, HostUseEnforcer, LocalUsePolicy, UseDecision};

#[test]
fn host_use_enforcer_enforces_local_limit_without_consuming_on_denial() {
    let grant = CapabilityGrant::new("grant-42", "blob.put", "actor-a");
    let policy = LocalUsePolicy::limited(2);
    assert!(policy.is_limited());
    assert!(!policy.is_unlimited());

    let mut enforcer = HostUseEnforcer::new(&grant, policy);
    assert_eq!(enforcer.grant_id, "grant-42");
    assert!(enforcer.would_admit());
    assert!(!enforcer.is_exhausted());
    assert_eq!(enforcer.remaining(), Some(2));

    let first = enforcer.record_use();
    assert!(first.is_admitted());
    assert!(!first.is_denied());
    assert_eq!(
        first,
        UseDecision::Admitted {
            used: 1,
            remaining: Some(1)
        }
    );

    let second = enforcer.record_use();
    assert_eq!(
        second,
        UseDecision::Admitted {
            used: 2,
            remaining: Some(0)
        }
    );
    assert!(enforcer.is_exhausted());
    assert!(!enforcer.would_admit());
    assert_eq!(enforcer.remaining(), Some(0));

    // Repeated denials never increment `used`.
    let denied = enforcer.record_use();
    assert!(denied.is_denied());
    assert!(!denied.is_admitted());
    assert_eq!(denied, UseDecision::DeniedLocalLimit { limit: 2 });
    assert_eq!(enforcer.used, 2);
}

#[test]
fn host_use_enforcer_unlimited_saturates_and_set_policy_preserves_monotonic_used() {
    let grant = CapabilityGrant::new("grant-99", "sync.read", "actor-b");
    let unlimited = LocalUsePolicy::unlimited();
    assert!(unlimited.is_unlimited());
    assert!(!unlimited.is_limited());

    let mut enforcer = HostUseEnforcer::new(&grant, unlimited);
    enforcer.used = u64::MAX;
    assert_eq!(enforcer.remaining(), None);
    assert_eq!(
        enforcer.record_use(),
        UseDecision::Admitted {
            used: u64::MAX,
            remaining: None
        }
    );

    // Switching to a finite policy preserves the monotonic counter and denies immediately.
    enforcer.set_policy(LocalUsePolicy::limited(10));
    assert!(enforcer.is_exhausted());
    assert_eq!(enforcer.remaining(), Some(0));
    assert_eq!(
        enforcer.record_use(),
        UseDecision::DeniedLocalLimit { limit: 10 }
    );
}
