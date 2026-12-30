//! Integration tests for `id_store::use_count_bounds` (#22349).

use id_store::use_count_bounds::{CapabilityGrant, HostUseEnforcer, LocalUsePolicy, UseDecision};

#[test]
fn limited_enforcer_tracks_budget_and_denials_do_not_consume() {
    let grant = CapabilityGrant::new("grant-001", "blob.read", "actor-alpha");
    let policy = LocalUsePolicy::limited(2);
    assert!(policy.is_limited());
    assert!(!policy.is_unlimited());

    let mut enforcer = HostUseEnforcer::new(&grant, policy);
    assert_eq!(enforcer.grant_id, "grant-001");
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
            remaining: Some(1),
        }
    );

    let second = enforcer.record_use();
    assert_eq!(
        second,
        UseDecision::Admitted {
            used: 2,
            remaining: Some(0),
        }
    );
    assert!(!enforcer.would_admit());
    assert!(enforcer.is_exhausted());
    assert_eq!(enforcer.remaining(), Some(0));

    let denied = enforcer.record_use();
    assert!(denied.is_denied());
    assert!(!denied.is_admitted());
    assert_eq!(denied, UseDecision::DeniedLocalLimit { limit: 2 });
    assert_eq!(enforcer.used, 2);
    assert_eq!(enforcer.remaining(), Some(0));
}

#[test]
fn zero_limit_denies_immediately_without_incrementing() {
    let grant = CapabilityGrant::new("grant-zero", "sync.push", "actor-beta");
    let mut enforcer = HostUseEnforcer::new(&grant, LocalUsePolicy::limited(0));

    assert!(!enforcer.would_admit());
    assert!(enforcer.is_exhausted());
    assert_eq!(enforcer.remaining(), Some(0));
    assert_eq!(
        enforcer.record_use(),
        UseDecision::DeniedLocalLimit { limit: 0 }
    );
    assert_eq!(enforcer.used, 0);
}

#[test]
fn unlimited_enforcer_admits_and_saturates_at_u64_max() {
    let grant = CapabilityGrant::new("grant-unlim", "doc.read", "actor-gamma");
    let policy = LocalUsePolicy::unlimited();
    assert!(policy.is_unlimited());
    assert!(!policy.is_limited());

    let mut enforcer = HostUseEnforcer::new(&grant, policy);
    assert!(enforcer.would_admit());
    assert!(!enforcer.is_exhausted());
    assert_eq!(enforcer.remaining(), None);

    enforcer.used = u64::MAX - 1;
    assert_eq!(
        enforcer.record_use(),
        UseDecision::Admitted {
            used: u64::MAX,
            remaining: None,
        }
    );
    assert_eq!(
        enforcer.record_use(),
        UseDecision::Admitted {
            used: u64::MAX,
            remaining: None,
        }
    );
    assert_eq!(enforcer.used, u64::MAX);
}

#[test]
fn set_policy_preserves_monotonic_used_count() {
    let grant = CapabilityGrant::new("grant-dyn", "relay.publish", "actor-delta");
    let mut enforcer = HostUseEnforcer::new(&grant, LocalUsePolicy::limited(5));

    assert!(enforcer.record_use().is_admitted());
    assert!(enforcer.record_use().is_admitted());
    assert_eq!(enforcer.used, 2);

    // Tightening policy to current count exhausts immediately without resetting `used`.
    enforcer.set_policy(LocalUsePolicy::limited(2));
    assert!(enforcer.is_exhausted());
    assert_eq!(enforcer.remaining(), Some(0));
    assert_eq!(
        enforcer.record_use(),
        UseDecision::DeniedLocalLimit { limit: 2 }
    );

    // Widening policy unlocks remaining headroom from the existing count.
    enforcer.set_policy(LocalUsePolicy::limited(4));
    assert!(enforcer.would_admit());
    assert_eq!(enforcer.remaining(), Some(2));
    assert_eq!(
        enforcer.record_use(),
        UseDecision::Admitted {
            used: 3,
            remaining: Some(1),
        }
    );

    // Switching to unlimited keeps the accumulated count.
    enforcer.set_policy(LocalUsePolicy::unlimited());
    assert_eq!(enforcer.remaining(), None);
    assert_eq!(
        enforcer.record_use(),
        UseDecision::Admitted {
            used: 4,
            remaining: None,
        }
    );
}

#[test]
fn partition_safe_independent_hosts_diverge_on_same_grant() {
    let grant = CapabilityGrant::new("grant-shared", "graph.query", "actor-epsilon");
    let mut host_a = HostUseEnforcer::new(&grant, LocalUsePolicy::limited(1));
    let mut host_b = HostUseEnforcer::new(&grant, LocalUsePolicy::limited(3));

    assert!(host_a.record_use().is_admitted());
    assert!(host_a.record_use().is_denied());

    assert!(host_b.record_use().is_admitted());
    assert!(host_b.record_use().is_admitted());
    assert!(host_b.record_use().is_admitted());
    assert!(host_b.record_use().is_denied());

    assert_eq!(host_a.used, 1);
    assert_eq!(host_b.used, 3);
    assert_eq!(grant.grant_id, "grant-shared");
}

#[test]
fn serde_roundtrip_and_deny_unknown_fields_enforced() {
    let grant = CapabilityGrant::new("grant-serde", "store.read", "actor-zeta");
    let grant_json = serde_json::to_string(&grant);
    assert!(grant_json.is_ok());
    if let Ok(encoded) = grant_json {
        let decoded: Result<CapabilityGrant, _> = serde_json::from_str(&encoded);
        assert_eq!(decoded.ok(), Some(grant.clone()));
    }

    // Protocol grants must reject unknown use-count fields.
    let rogue_grant = r#"{"grant_id":"g1","capability":"store.read","holder":"a1","max_uses":5}"#;
    let rogue_parsed: Result<CapabilityGrant, _> = serde_json::from_str(rogue_grant);
    assert!(rogue_parsed.is_err());

    let mut enforcer = HostUseEnforcer::new(&grant, LocalUsePolicy::limited(4));
    assert!(enforcer.record_use().is_admitted());
    let enforcer_json = serde_json::to_string(&enforcer);
    assert!(enforcer_json.is_ok());
    if let Ok(encoded) = enforcer_json {
        let decoded: Result<HostUseEnforcer, _> = serde_json::from_str(&encoded);
        assert_eq!(decoded.ok(), Some(enforcer));
    }
}
