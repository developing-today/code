//! Integration tests for `id_store::use_count_bounds` partition-safe grant
//! serialization, host-local use enforcement, saturation, and policy updates.
//!
//! Refs #22349.

use id_store::use_count_bounds::{
    CapabilityGrant, HostUseEnforcer, LocalUsePolicy, UseDecision,
};

#[test]
fn protocol_grant_serialization_omits_use_count_and_rejects_unknown_fields() {
    let grant = CapabilityGrant::new("grant-42", "blob.write", "node-alpha");
    let json = serde_json::to_string(&grant);
    assert!(json.is_ok());
    if let Ok(encoded) = json {
        for forbidden in ["use_count", "max_uses", "used", "limit", "remaining"] {
            assert!(!encoded.contains(forbidden));
        }
        let roundtrip: Result<CapabilityGrant, _> = serde_json::from_str(&encoded);
        assert_eq!(roundtrip.ok(), Some(grant));
    }

    let with_extra = r#"{"grant_id":"g","capability":"c","holder":"h","max_uses":5}"#;
    let parsed: Result<CapabilityGrant, _> = serde_json::from_str(with_extra);
    assert!(parsed.is_err());
}

#[test]
fn limited_host_enforcer_tracks_remaining_denies_at_limit_and_preserves_used_on_denial() {
    let grant = CapabilityGrant::new("grant-lim", "net.fetch", "actor-1");
    let policy = LocalUsePolicy::limited(2);
    assert!(policy.is_limited());
    assert!(!policy.is_unlimited());

    let mut enforcer = HostUseEnforcer::new(&grant, policy);
    assert_eq!(enforcer.grant_id, "grant-lim");
    assert!(enforcer.would_admit());
    assert!(!enforcer.is_exhausted());
    assert_eq!(enforcer.remaining(), Some(2));

    let d1 = enforcer.record_use();
    assert_eq!(
        d1,
        UseDecision::Admitted {
            used: 1,
            remaining: Some(1),
        }
    );
    assert!(d1.is_admitted());
    assert!(!d1.is_denied());

    let d2 = enforcer.record_use();
    assert_eq!(
        d2,
        UseDecision::Admitted {
            used: 2,
            remaining: Some(0),
        }
    );
    assert!(!enforcer.would_admit());
    assert!(enforcer.is_exhausted());
    assert_eq!(enforcer.remaining(), Some(0));

    let d3 = enforcer.record_use();
    assert_eq!(d3, UseDecision::DeniedLocalLimit { limit: 2 });
    assert!(d3.is_denied());
    assert!(!d3.is_admitted());
    assert_eq!(enforcer.used, 2);
}

#[test]
fn unlimited_policy_saturates_at_u64_max_and_preserves_count_across_policy_tightening() {
    let grant = CapabilityGrant::new("grant-unlim", "kv.read", "actor-2");
    let policy = LocalUsePolicy::unlimited();
    assert!(policy.is_unlimited());
    assert!(!policy.is_limited());

    let mut enforcer = HostUseEnforcer::new(&grant, policy);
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

    // Tightening policy keeps the monotonic used counter and immediately exhausts.
    enforcer.set_policy(LocalUsePolicy::limited(10));
    assert!(enforcer.is_exhausted());
    assert_eq!(enforcer.remaining(), Some(0));
    assert_eq!(
        enforcer.record_use(),
        UseDecision::DeniedLocalLimit { limit: 10 }
    );
}

#[test]
fn independent_hosts_diverge_locally_without_mutating_shared_grant() {
    let grant = CapabilityGrant::new("grant-shared", "sync.pull", "replica-set");
    let mut host_a = HostUseEnforcer::new(&grant, LocalUsePolicy::limited(1));
    let mut host_b = HostUseEnforcer::new(&grant, LocalUsePolicy::limited(3));

    assert!(host_a.record_use().is_admitted());
    assert!(host_a.record_use().is_denied());

    assert!(host_b.record_use().is_admitted());
    assert!(host_b.record_use().is_admitted());
    assert_eq!(host_b.remaining(), Some(1));
    assert_eq!(grant.grant_id, "grant-shared");
}
