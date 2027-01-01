//! Defensive offline-replay and adversarial boundary tests for [`id_core::lease`].
//!
//! Covers epoch fencing across expiry/reap/regrant, exclusive-domain hijack
//! rejection, monotonic renewal-ceiling ratcheting, batch `renew_all` isolation,
//! idempotent cancellation, `WireLease::anchor` clock-skew saturation, and
//! strict `deny_unknown_fields` wire deserialization (Refs #21470).

use std::collections::BTreeMap;

use id_core::lease::{
    CancelOutcome, LeaseDomain, LeaseError, LeaseId, LeasePolicy, LeaseTable, WireLease,
};

const SCOPE_A: [u8; 32] = [0x11; 32];
const SCOPE_B: [u8; 32] = [0x22; 32];

fn exclusive_policy(max_ttl_ms: u64, max_renew_ttl_ms: u64, renewable: bool) -> LeasePolicy {
    LeasePolicy {
        max_ttl_ms,
        max_renew_ttl_ms,
        renewable,
        exclusive: true,
    }
}

fn shared_policy(max_ttl_ms: u64, max_renew_ttl_ms: u64, renewable: bool) -> LeasePolicy {
    LeasePolicy {
        max_ttl_ms,
        max_renew_ttl_ms,
        renewable,
        exclusive: false,
    }
}

#[test]
fn replayed_wire_lease_after_expiry_and_reap_remains_fenced_across_regrant() -> Result<(), String> {
    let mut table = LeaseTable::new();
    table.set_policy(
        LeaseDomain::WriteEpoch,
        exclusive_policy(5_000, 2_000, true),
    );

    let lease_a = table
        .grant(LeaseDomain::WriteEpoch, "holder-a", SCOPE_A, 5_000, 1_000)
        .map_err(|err| format!("initial grant failed: {err:?}"))?;
    assert_eq!(lease_a.epoch, 1);
    assert_eq!(lease_a.granted_ttl_ms, 5_000);

    // Live strictly before deadline (half-open [1_000, 6_000)).
    assert!(table.is_live(lease_a.id, 5_999));
    assert!(table.live_lease(lease_a.id, 5_999).is_some());
    assert_eq!(
        table.check_fence(LeaseDomain::WriteEpoch, &SCOPE_A, 1, 5_999),
        Ok(())
    );

    // At exact deadline, lease is no longer live and fence rejects writes.
    assert!(!table.is_live(lease_a.id, 6_000));
    assert!(table.live_lease(lease_a.id, 6_000).is_none());
    assert_eq!(
        table.check_fence(LeaseDomain::WriteEpoch, &SCOPE_A, 1, 6_000),
        Err(LeaseError::NotLeased)
    );
    assert_eq!(
        table.renew(lease_a.id, "holder-a", 1_000, 6_000),
        Err(LeaseError::Expired(lease_a.id))
    );

    // Reap drops the lapsed lease but preserves the scope epoch watermark.
    let reaped = table.reap(6_000);
    assert_eq!(reaped, vec![lease_a.id]);
    assert_eq!(
        table.renew(lease_a.id, "holder-a", 1_000, 6_001),
        Err(LeaseError::Unknown(lease_a.id))
    );

    // Re-granting the same scope advances the fencing epoch strictly to 2.
    let lease_b = table
        .grant(LeaseDomain::WriteEpoch, "holder-b", SCOPE_A, 5_000, 6_000)
        .map_err(|err| format!("re-grant failed: {err:?}"))?;
    assert_eq!(lease_b.epoch, 2);
    assert_ne!(lease_b.id, lease_a.id);

    // Delayed replay from partitioned holder-a carrying epoch 1 is fenced out.
    assert_eq!(
        table.check_fence(LeaseDomain::WriteEpoch, &SCOPE_A, 1, 6_500),
        Err(LeaseError::StaleEpoch {
            presented: 1,
            current: 2,
        })
    );
    // Future fabricated epoch is also rejected as stale.
    assert_eq!(
        table.check_fence(LeaseDomain::WriteEpoch, &SCOPE_A, 3, 6_500),
        Err(LeaseError::StaleEpoch {
            presented: 3,
            current: 2,
        })
    );
    assert_eq!(
        table.check_fence(LeaseDomain::WriteEpoch, &SCOPE_A, 2, 6_500),
        Ok(())
    );
    Ok(())
}

#[test]
fn exclusive_domain_blocks_hijack_and_isolates_scopes_and_domains() -> Result<(), String> {
    let mut table = LeaseTable::new();
    table.set_policy(
        LeaseDomain::WriteEpoch,
        exclusive_policy(10_000, 5_000, true),
    );
    table.set_policy(LeaseDomain::Capability, shared_policy(10_000, 5_000, true));

    let first = table
        .grant(LeaseDomain::WriteEpoch, "alice", SCOPE_A, 8_000, 100)
        .map_err(|err| format!("first grant failed: {err:?}"))?;

    // Exclusive conflict on same (domain, scope) while live.
    assert_eq!(
        table.grant(LeaseDomain::WriteEpoch, "mallory", SCOPE_A, 4_000, 500),
        Err(LeaseError::Conflict(first.id))
    );

    // Conflict must not advance epoch or disturb alice's live fence.
    assert_eq!(
        table.check_fence(LeaseDomain::WriteEpoch, &SCOPE_A, 1, 500),
        Ok(())
    );

    // Wrong holder cannot renew or cancel alice's lease.
    assert_eq!(
        table.renew(first.id, "mallory", 2_000, 500),
        Err(LeaseError::WrongHolder(first.id))
    );
    assert_eq!(
        table.cancel(first.id, "mallory"),
        Err(LeaseError::WrongHolder(first.id))
    );
    assert!(table.is_live(first.id, 500));

    // Different scope in same exclusive domain and same scope in another domain stay isolated.
    let other_scope = table
        .grant(LeaseDomain::WriteEpoch, "bob", SCOPE_B, 4_000, 500)
        .map_err(|err| format!("other-scope grant failed: {err:?}"))?;
    assert_eq!(other_scope.epoch, 1);

    let other_domain = table
        .grant(LeaseDomain::Capability, "bob", SCOPE_A, 4_000, 500)
        .map_err(|err| format!("other-domain grant failed: {err:?}"))?;
    assert_eq!(other_domain.epoch, 1);
    Ok(())
}

#[test]
fn policy_ratchet_prevents_renewal_ceiling_widening_and_preserves_state_on_refusal()
-> Result<(), String> {
    let mut table = LeaseTable::new();
    table.set_policy(
        LeaseDomain::WorldSession,
        exclusive_policy(60_000, 30_000, true),
    );

    let lease = table
        .grant(LeaseDomain::WorldSession, "alice", SCOPE_A, 40_000, 1_000)
        .map_err(|err| format!("initial grant failed: {err:?}"))?;
    assert_eq!(lease.epoch, 1);
    assert_eq!(lease.max_renew_ttl_ms, 30_000);

    // Tighten policy ceiling to 10_000 and renew: stored ceiling ratchets down to 10_000.
    table.set_policy(
        LeaseDomain::WorldSession,
        exclusive_policy(60_000, 10_000, true),
    );
    let tightened = table
        .renew(lease.id, "alice", 25_000, 5_000)
        .map_err(|err| format!("tightened renew failed: {err:?}"))?;
    assert_eq!(tightened.epoch, 1);
    assert_eq!(tightened.granted_ttl_ms, 10_000);
    assert_eq!(tightened.max_renew_ttl_ms, 10_000);

    // Relax policy back to 60_000: stored ceiling must NOT widen past 10_000.
    table.set_policy(
        LeaseDomain::WorldSession,
        exclusive_policy(60_000, 60_000, true),
    );
    let after_relax = table
        .renew(lease.id, "alice", 50_000, 10_000)
        .map_err(|err| format!("post-relax renew failed: {err:?}"))?;
    assert_eq!(after_relax.epoch, 1);
    assert_eq!(after_relax.granted_ttl_ms, 10_000);
    assert_eq!(after_relax.max_renew_ttl_ms, 10_000);

    // Disabling renewability refuses renewal without cutting short the active deadline (20_000).
    table.set_policy(
        LeaseDomain::WorldSession,
        exclusive_policy(60_000, 10_000, false),
    );
    assert_eq!(
        table.renew(lease.id, "alice", 5_000, 12_000),
        Err(LeaseError::NotRenewable(lease.id))
    );
    assert!(table.is_live(lease.id, 19_999));
    assert!(!table.is_live(lease.id, 20_000));

    // Zero renewal ceiling on a renewable policy also refuses renewal cleanly.
    table.set_policy(LeaseDomain::WorldSession, exclusive_policy(60_000, 0, true));
    assert_eq!(
        table.renew(lease.id, "alice", 5_000, 12_000),
        Err(LeaseError::NotRenewable(lease.id))
    );
    Ok(())
}

#[test]
fn renew_all_isolates_adversarial_entries_and_cancel_is_idempotent() -> Result<(), String> {
    let mut table = LeaseTable::new();
    table.set_policy(LeaseDomain::GrantHold, shared_policy(20_000, 10_000, true));

    let valid = table
        .grant(LeaseDomain::GrantHold, "alice", SCOPE_A, 10_000, 1_000)
        .map_err(|err| format!("valid grant failed: {err:?}"))?;
    let zero_req = table
        .grant(LeaseDomain::GrantHold, "alice", SCOPE_B, 10_000, 1_000)
        .map_err(|err| format!("zero_req grant failed: {err:?}"))?;
    let expired = table
        .grant(LeaseDomain::GrantHold, "alice", SCOPE_A, 2_000, 1_000)
        .map_err(|err| format!("expired grant failed: {err:?}"))?;
    let other_holder = table
        .grant(LeaseDomain::GrantHold, "bob", SCOPE_A, 10_000, 1_000)
        .map_err(|err| format!("bob grant failed: {err:?}"))?;
    let unknown_id = LeaseId(9_999);

    let mut requests = BTreeMap::new();
    requests.insert(valid.id, 8_000);
    requests.insert(zero_req.id, 0);
    requests.insert(expired.id, 5_000);
    requests.insert(other_holder.id, 5_000);
    requests.insert(unknown_id, 5_000);

    let results = table.renew_all("alice", &requests, 5_000);
    assert_eq!(results.len(), 5);
    let renewed = results
        .get(&valid.id)
        .ok_or_else(|| "missing valid result".to_string())?
        .as_ref()
        .map_err(|err| format!("expected valid renewal, got {err:?}"))?;
    assert_eq!(renewed.granted_ttl_ms, 8_000);
    assert_eq!(
        results.get(&zero_req.id),
        Some(&Err(LeaseError::ZeroDuration))
    );
    assert_eq!(
        results.get(&expired.id),
        Some(&Err(LeaseError::Expired(expired.id)))
    );
    assert_eq!(
        results.get(&other_holder.id),
        Some(&Err(LeaseError::WrongHolder(other_holder.id)))
    );
    assert_eq!(
        results.get(&unknown_id),
        Some(&Err(LeaseError::Unknown(unknown_id)))
    );

    // Owner cancellation drops lease immediately and is idempotent on retry.
    assert_eq!(
        table.cancel(valid.id, "alice"),
        Ok(CancelOutcome::Cancelled)
    );
    assert_eq!(
        table.cancel(valid.id, "alice"),
        Ok(CancelOutcome::AlreadyGone)
    );
    assert!(!table.is_live(valid.id, 5_001));
    Ok(())
}

#[test]
fn wire_lease_anchor_clock_skew_and_u64_max_saturation_fail_safe() -> Result<(), String> {
    let mut table = LeaseTable::new();
    table.set_policy(
        LeaseDomain::NamespaceRegistration,
        exclusive_policy(10_000, 5_000, true),
    );

    // Near-u64::MAX grant must saturate deadline without wraparound.
    let near_max = u64::MAX - 10;
    let lease = table
        .grant(
            LeaseDomain::NamespaceRegistration,
            "alice",
            SCOPE_A,
            1_000,
            near_max,
        )
        .map_err(|err| format!("near-max grant failed: {err:?}"))?;
    assert!(table.is_live(lease.id, u64::MAX - 1));
    assert!(!table.is_live(lease.id, u64::MAX));

    // Anchor with margin >= granted_ttl_ms produces an immediately non-live lease.
    let expired_on_arrival = lease.clone().anchor(10_000, 1_000);
    assert!(!expired_on_arrival.is_live(10_000));
    assert_eq!(expired_on_arrival.remaining_ms(10_000), 0);

    let oversized_margin = lease.clone().anchor(10_000, u64::MAX);
    assert!(!oversized_margin.is_live(10_000));
    assert_eq!(oversized_margin.remaining_ms(10_000), 0);

    // Anchor near u64::MAX saturates without integer overflow.
    let anchored_max = lease.anchor(u64::MAX - 5, 0);
    assert_eq!(anchored_max.deadline_ms, u64::MAX);
    assert!(anchored_max.is_live(u64::MAX - 1));
    assert!(!anchored_max.is_live(u64::MAX));
    Ok(())
}

#[test]
fn wire_serde_rejects_unknown_fields_and_grant_rejects_invalid_inputs() -> Result<(), String> {
    let mut table = LeaseTable::new();
    assert_eq!(
        table.grant(LeaseDomain::Capability, "   ", SCOPE_A, 1_000, 100),
        Err(LeaseError::InvalidHolder)
    );
    assert_eq!(
        table.grant(LeaseDomain::Capability, "alice", SCOPE_A, 0, 100),
        Err(LeaseError::ZeroDuration)
    );
    assert_eq!(
        table.grant(LeaseDomain::Capability, "alice", SCOPE_A, 1_000, 100),
        Err(LeaseError::NoPolicy(LeaseDomain::Capability))
    );

    table.set_policy(LeaseDomain::Capability, shared_policy(0, 1_000, true));
    assert_eq!(
        table.grant(LeaseDomain::Capability, "alice", SCOPE_A, 1_000, 100),
        Err(LeaseError::ZeroDuration)
    );

    // LeasePolicy rejects unknown fields via deny_unknown_fields.
    let bad_policy_json = r#"{"max_ttl_ms":1000,"max_renew_ttl_ms":500,"renewable":true,"exclusive":false,"injected":1}"#;
    assert!(serde_json::from_str::<LeasePolicy>(bad_policy_json).is_err());

    // WireLease round-trips cleanly and rejects unknown injected fields.
    table.set_policy(LeaseDomain::Capability, shared_policy(5_000, 2_000, true));
    let wire = table
        .grant(LeaseDomain::Capability, "alice", SCOPE_A, 3_000, 100)
        .map_err(|err| format!("grant failed: {err:?}"))?;
    let json = serde_json::to_string(&wire).map_err(|err| format!("serialize failed: {err}"))?;
    let parsed: WireLease =
        serde_json::from_str(&json).map_err(|err| format!("deserialize failed: {err}"))?;
    assert_eq!(parsed, wire);

    let mut value: serde_json::Value =
        serde_json::from_str(&json).map_err(|err| format!("value parse failed: {err}"))?;
    if let Some(obj) = value.as_object_mut() {
        obj.insert("forged_epoch".to_string(), serde_json::Value::from(999u64));
    }
    let poisoned =
        serde_json::to_string(&value).map_err(|err| format!("poison serialize failed: {err}"))?;
    assert!(serde_json::from_str::<WireLease>(&poisoned).is_err());
    Ok(())
}
