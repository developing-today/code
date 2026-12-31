//! Property-based tests for `world::admission_lease` (`SignedAdmissionLease`,
//! `ReplicaAdmissionGate`) and `world::provider_broker` audit wave 48 (Refs #20785).

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeSet;

use ed25519_dalek::SigningKey;
use id_worlds::world::{
    AdmissionLeaseError, MAX_ADMISSION_LEASE_DURATION_MS, ReplicaAdmissionGate,
    SignedAdmissionLease,
};
use proptest::prelude::*;

fn arb_world_id() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9_-]{1,16}"
}

proptest! {
    #[test]
    fn signed_admission_lease_issue_bounds_and_window_verification(
        key_bytes in any::<[u8; 32]>(),
        other_bytes in any::<[u8; 32]>(),
        world_id in arb_world_id(),
        now_ms in 1_000u64..10_000_000_000,
        duration_ms in 1u64..=MAX_ADMISSION_LEASE_DURATION_MS,
        offset_frac in 0u64..100,
    ) {
        let key = SigningKey::from_bytes(&key_bytes);
        let pub_bytes = *key.verifying_key().as_bytes();

        // Zero duration or duration above MAX_ADMISSION_LEASE_DURATION_MS must not issue.
        prop_assert!(SignedAdmissionLease::issue(&world_id, &key, now_ms, 0).is_none());
        prop_assert!(
            SignedAdmissionLease::issue(
                &world_id,
                &key,
                now_ms,
                MAX_ADMISSION_LEASE_DURATION_MS.saturating_add(1),
            )
            .is_none()
        );
        prop_assert!(SignedAdmissionLease::issue("   ", &key, now_ms, duration_ms).is_none());

        let signed = SignedAdmissionLease::issue(&world_id, &key, now_ms, duration_ms)
            .expect("valid lease must issue");
        prop_assert_eq!(signed.lease.duration_ms(), duration_ms);

        // JSON serde round-trip preserves exact signed lease.
        let encoded = serde_json::to_string(&signed).expect("serialize SignedAdmissionLease");
        let decoded: SignedAdmissionLease =
            serde_json::from_str(&encoded).expect("deserialize SignedAdmissionLease");
        prop_assert_eq!(&decoded, &signed);

        // Inside [now_ms, now_ms + duration_ms) verifies and admits.
        let inside_delta = (duration_ms - 1).min(duration_ms / 100 * offset_frac);
        let inside_t = now_ms + inside_delta;
        prop_assert!(signed.lease.is_within_window(inside_t));
        prop_assert!(!signed.is_expired(inside_t));
        prop_assert_eq!(signed.remaining_ms(inside_t), duration_ms - inside_delta);
        prop_assert!(signed.verify(pub_bytes, &world_id, inside_t).is_ok());

        // At or after expiry fails closed with Expired.
        let end_t = now_ms + duration_ms;
        prop_assert!(signed.is_expired(end_t));
        prop_assert_eq!(signed.remaining_ms(end_t), 0);
        prop_assert_eq!(
            signed.verify(pub_bytes, &world_id, end_t),
            Err(AdmissionLeaseError::Expired)
        );

        // Wrong world fails closed.
        let other_world = format!("{world_id}-other");
        prop_assert_eq!(
            signed.verify(pub_bytes, &other_world, inside_t),
            Err(AdmissionLeaseError::WrongWorld)
        );

        // Wrong pinned source fails closed when keys differ.
        let other_pub = *SigningKey::from_bytes(&other_bytes).verifying_key().as_bytes();
        if other_pub != pub_bytes {
            prop_assert_eq!(
                signed.verify(other_pub, &world_id, inside_t),
                Err(AdmissionLeaseError::WrongSource)
            );
        }
    }

    #[test]
    fn replica_admission_gate_preserves_existing_participants_and_gates_spectators(
        key_bytes in any::<[u8; 32]>(),
        world_id in arb_world_id(),
        existing in prop::collection::btree_set(1u64..100, 0..16),
        spectator in 101u64..1_000,
        now_ms in 1_000u64..1_000_000_000,
        duration_ms in 10u64..1_000_000,
    ) {
        let key = SigningKey::from_bytes(&key_bytes);
        let pub_bytes = *key.verifying_key().as_bytes();

        // Gate without lease admits all existing participants and refuses spectators with NoLease.
        let mut gate = ReplicaAdmissionGate::new(None, pub_bytes, world_id.clone(), existing.clone());
        prop_assert_eq!(gate.world_id(), world_id.as_str());
        prop_assert!(!gate.has_lease());
        prop_assert_eq!(gate.existing_count(), existing.len());
        prop_assert_eq!(gate.remaining_ms(now_ms), 0);

        for &pid in &existing {
            prop_assert!(gate.is_existing(pid));
            prop_assert!(gate.admit(pid, now_ms).is_ok());
        }
        prop_assert!(!gate.is_existing(spectator));
        prop_assert_eq!(gate.admit(spectator, now_ms), Err(AdmissionLeaseError::NoLease));

        // Installing a valid lease admits the spectator within window, then refuses at expiry.
        let signed = SignedAdmissionLease::issue(&world_id, &key, now_ms, duration_ms)
            .expect("valid lease");
        gate.replace_lease(Some(signed));
        prop_assert!(gate.has_lease());
        prop_assert!(gate.admit(spectator, now_ms).is_ok());
        prop_assert_eq!(
            gate.admit(spectator, now_ms + duration_ms),
            Err(AdmissionLeaseError::Expired)
        );
        // Existing participants remain admitted even after lease expiry.
        for &pid in &existing {
            prop_assert!(gate.admit(pid, now_ms + duration_ms).is_ok());
        }
    }
}
