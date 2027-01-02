//! Property-based invariant tests for `id_worlds::world::admission_lease` (Wave 223, Refs #20785).

use std::collections::BTreeSet;

use ed25519_dalek::SigningKey;
use id_worlds::world::{
    ADMISSION_LEASE_VERSION, AdmissionLeaseError, MAX_ADMISSION_LEASE_DURATION_MS,
    ReplicaAdmissionGate, SignedAdmissionLease,
};
use proptest::prelude::*;

fn valid_world_id() -> impl Strategy<Value = String> {
    "[a-zA-Z0-9][a-zA-Z0-9_-]{0,31}"
}

fn signing_key_bytes() -> impl Strategy<Value = [u8; 32]> {
    any::<[u8; 32]>()
}

proptest! {
    #[test]
    fn issued_lease_lifecycle_window_remaining_and_serde_roundtrip(
        world_id in valid_world_id(),
        secret in signing_key_bytes(),
        now_ms in 1u64..=(u64::MAX - MAX_ADMISSION_LEASE_DURATION_MS - 1_000),
        duration_ms in 1u64..=MAX_ADMISSION_LEASE_DURATION_MS,
        mid_frac_num in 0u64..=100,
        after_delta in 0u64..=1_000,
    ) {
        let key = SigningKey::from_bytes(&secret);
        let pinned_source = *key.verifying_key().as_bytes();
        let Some(signed) = SignedAdmissionLease::issue(&world_id, &key, now_ms, duration_ms) else {
            prop_assert!(false, "valid inputs must issue a signed admission lease");
            return Ok(());
        };

        prop_assert_eq!(signed.lease.version, ADMISSION_LEASE_VERSION);
        prop_assert_eq!(signed.lease.world_id.as_str(), world_id.as_str());
        prop_assert_eq!(signed.lease.source, pinned_source);
        prop_assert_eq!(signed.lease.issued_at_unix_ms, now_ms);
        prop_assert_eq!(signed.lease.expires_at_unix_ms, now_ms + duration_ms);
        prop_assert_eq!(signed.lease.duration_ms(), duration_ms);

        // JSON serialization round-trip preserves payload and signature verification.
        let Ok(json) = serde_json::to_string(&signed) else {
            prop_assert!(false, "SignedAdmissionLease must serialize to JSON");
            return Ok(());
        };
        let Ok(decoded) = serde_json::from_str::<SignedAdmissionLease>(&json) else {
            prop_assert!(false, "SignedAdmissionLease must deserialize from JSON");
            return Ok(());
        };
        prop_assert_eq!(&decoded, &signed);

        // Before issuance: NotYetValid, not expired, zero remaining.
        let before = now_ms - 1;
        prop_assert!(!decoded.lease.is_within_window(before));
        prop_assert!(!decoded.is_expired(before));
        prop_assert_eq!(decoded.remaining_ms(before), 0);
        prop_assert_eq!(
            decoded.verify(pinned_source, &world_id, before),
            Err(AdmissionLeaseError::NotYetValid)
        );
        prop_assert!(!decoded.admits_new_spectator(pinned_source, &world_id, before));

        // At issuance and strictly inside [issued, expires): Ok.
        let mid_offset = (u128::from(duration_ms - 1) * u128::from(mid_frac_num)) / 100;
        let Ok(mid_offset_u64) = u64::try_from(mid_offset) else {
            prop_assert!(false, "mid offset must fit in u64");
            return Ok(());
        };
        let inside = now_ms + mid_offset_u64;
        prop_assert!(decoded.lease.is_within_window(inside));
        prop_assert!(!decoded.is_expired(inside));
        prop_assert_eq!(decoded.remaining_ms(inside), decoded.lease.expires_at_unix_ms - inside);
        prop_assert_eq!(decoded.verify(pinned_source, &world_id, inside), Ok(()));
        prop_assert!(decoded.admits_new_spectator(pinned_source, &world_id, inside));

        // At and after expiry: Expired, zero remaining.
        let expired_at = decoded.lease.expires_at_unix_ms.saturating_add(after_delta);
        prop_assert!(!decoded.lease.is_within_window(expired_at));
        prop_assert!(decoded.is_expired(expired_at));
        prop_assert_eq!(decoded.remaining_ms(expired_at), 0);
        prop_assert_eq!(
            decoded.verify(pinned_source, &world_id, expired_at),
            Err(AdmissionLeaseError::Expired)
        );
        prop_assert!(!decoded.admits_new_spectator(pinned_source, &world_id, expired_at));
    }

    #[test]
    fn issue_rejects_invalid_worlds_zero_overlong_and_overflowing_durations(
        secret in signing_key_bytes(),
        world_id in valid_world_id(),
        now_ms in 0u64..=(u64::MAX - MAX_ADMISSION_LEASE_DURATION_MS),
        over_delta in 1u64..=10_000_000,
        valid_duration in 1u64..=MAX_ADMISSION_LEASE_DURATION_MS,
    ) {
        let key = SigningKey::from_bytes(&secret);

        // Blank / whitespace-only and control-character world IDs are rejected.
        prop_assert!(SignedAdmissionLease::issue("", &key, now_ms, valid_duration).is_none());
        prop_assert!(SignedAdmissionLease::issue("   \t ", &key, now_ms, valid_duration).is_none());
        let with_ctrl = format!("{world_id}\n");
        prop_assert!(SignedAdmissionLease::issue(&with_ctrl, &key, now_ms, valid_duration).is_none());

        // Zero duration and over-bound duration are rejected.
        prop_assert!(SignedAdmissionLease::issue(&world_id, &key, now_ms, 0).is_none());
        let overlong = MAX_ADMISSION_LEASE_DURATION_MS.saturating_add(over_delta);
        prop_assert!(SignedAdmissionLease::issue(&world_id, &key, now_ms, overlong).is_none());

        // Overflowing window end (now + duration > u64::MAX) is rejected.
        let near_max = u64::MAX - valid_duration + 1;
        prop_assert!(SignedAdmissionLease::issue(&world_id, &key, near_max, valid_duration).is_none());
    }

    #[test]
    fn tampering_any_field_or_signature_invalidates_verification(
        world_id in valid_world_id(),
        other_world in valid_world_id(),
        secret in signing_key_bytes(),
        other_secret in signing_key_bytes(),
        now_ms in 0u64..=(u64::MAX - MAX_ADMISSION_LEASE_DURATION_MS - 10),
        duration_ms in 1u64..=(MAX_ADMISSION_LEASE_DURATION_MS - 1),
        bad_version in any::<u8>().prop_filter("non-v1", |v| *v != ADMISSION_LEASE_VERSION),
        sig_index in 0usize..64,
        flip_mask in 1u8..=u8::MAX,
    ) {
        let key = SigningKey::from_bytes(&secret);
        let pinned_source = *key.verifying_key().as_bytes();
        let Some(signed) = SignedAdmissionLease::issue(&world_id, &key, now_ms, duration_ms) else {
            prop_assert!(false, "valid inputs must issue a lease");
            return Ok(());
        };

        // Version mismatch -> UnsupportedVersion.
        let mut wrong_ver = signed.clone();
        wrong_ver.lease.version = bad_version;
        prop_assert_eq!(
            wrong_ver.verify(pinned_source, &world_id, now_ms),
            Err(AdmissionLeaseError::UnsupportedVersion)
        );
        prop_assert!(!AdmissionLeaseError::UnsupportedVersion.is_resync_recoverable());

        // Wrong pinned source -> WrongSource.
        let other_key = SigningKey::from_bytes(&other_secret);
        let other_source = *other_key.verifying_key().as_bytes();
        if other_source != pinned_source {
            prop_assert_eq!(
                signed.verify(other_source, &world_id, now_ms),
                Err(AdmissionLeaseError::WrongSource)
            );
        }
        prop_assert!(!AdmissionLeaseError::WrongSource.is_resync_recoverable());

        // Wrong world -> WrongWorld.
        if other_world != world_id {
            prop_assert_eq!(
                signed.verify(pinned_source, &other_world, now_ms),
                Err(AdmissionLeaseError::WrongWorld)
            );
        }
        prop_assert!(!AdmissionLeaseError::WrongWorld.is_resync_recoverable());

        // Extending expires_at_unix_ms by 1ms breaks signature.
        let mut extended = signed.clone();
        extended.lease.expires_at_unix_ms += 1;
        prop_assert_eq!(
            extended.verify(pinned_source, &world_id, now_ms),
            Err(AdmissionLeaseError::BadSignature)
        );

        // Extending beyond MAX_ADMISSION_LEASE_DURATION_MS hits ExcessiveDuration.
        let mut excessive = signed.clone();
        excessive.lease.expires_at_unix_ms = now_ms + MAX_ADMISSION_LEASE_DURATION_MS + 1;
        prop_assert_eq!(
            excessive.verify(pinned_source, &world_id, now_ms),
            Err(AdmissionLeaseError::ExcessiveDuration)
        );
        prop_assert!(!AdmissionLeaseError::ExcessiveDuration.is_resync_recoverable());

        // Flipping any signature byte -> BadSignature.
        let mut bad_sig = signed;
        if let Some(byte) = bad_sig.signature.get_mut(sig_index) {
            *byte ^= flip_mask;
        }
        prop_assert_eq!(
            bad_sig.verify(pinned_source, &world_id, now_ms),
            Err(AdmissionLeaseError::BadSignature)
        );
        prop_assert!(!AdmissionLeaseError::BadSignature.is_resync_recoverable());

        // Resync-recoverable partition check.
        prop_assert!(AdmissionLeaseError::Expired.is_resync_recoverable());
        prop_assert!(AdmissionLeaseError::NoLease.is_resync_recoverable());
        prop_assert!(AdmissionLeaseError::NotYetValid.is_resync_recoverable());
    }

    #[test]
    fn replica_admission_gate_preserves_existing_participants_and_gates_new_spectators(
        world_id in valid_world_id(),
        secret in signing_key_bytes(),
        existing_ids in prop::collection::btree_set(0u64..1_000, 0..16),
        candidate_id in 0u64..1_000,
        now_ms in 10u64..=(u64::MAX - MAX_ADMISSION_LEASE_DURATION_MS - 10_000),
        duration_ms in 1u64..=MAX_ADMISSION_LEASE_DURATION_MS,
    ) {
        let key = SigningKey::from_bytes(&secret);
        let pinned_source = *key.verifying_key().as_bytes();
        let is_existing = existing_ids.contains(&candidate_id);

        let mut gate = ReplicaAdmissionGate::new(
            None,
            pinned_source,
            world_id.clone(),
            existing_ids.clone(),
        );
        prop_assert_eq!(gate.world_id(), world_id.as_str());
        prop_assert_eq!(gate.existing_count(), existing_ids.len());
        prop_assert_eq!(gate.is_existing(candidate_id), is_existing);
        prop_assert!(!gate.has_lease());
        prop_assert!(gate.lease().is_none());
        prop_assert_eq!(gate.remaining_ms(now_ms), 0);

        // Without a lease: existing participants pass; new spectators fail with NoLease.
        if is_existing {
            prop_assert_eq!(gate.admit(candidate_id, now_ms), Ok(()));
        } else {
            prop_assert_eq!(gate.admit(candidate_id, now_ms), Err(AdmissionLeaseError::NoLease));
        }

        // Installing a valid lease admits both existing and new spectators within window.
        let Some(lease) = SignedAdmissionLease::issue(&world_id, &key, now_ms, duration_ms) else {
            prop_assert!(false, "valid inputs must issue a lease");
            return Ok(());
        };
        let expires = lease.lease.expires_at_unix_ms;
        gate.replace_lease(Some(lease));
        prop_assert!(gate.has_lease());
        prop_assert!(gate.lease().is_some());
        prop_assert_eq!(gate.remaining_ms(now_ms), duration_ms);
        prop_assert_eq!(gate.admit(candidate_id, now_ms), Ok(()));

        // After expiry: existing participants STILL pass; new spectators fail with Expired.
        prop_assert_eq!(gate.remaining_ms(expires), 0);
        if is_existing {
            prop_assert_eq!(gate.admit(candidate_id, expires), Ok(()));
        } else {
            prop_assert_eq!(gate.admit(candidate_id, expires), Err(AdmissionLeaseError::Expired));
        }

        // Replacing with a fresh lease after resync restores new spectator admission without
        // disturbing the cursor presence set.
        let Some(fresh) = SignedAdmissionLease::issue(&world_id, &key, expires, duration_ms) else {
            prop_assert!(false, "fresh lease must issue cleanly");
            return Ok(());
        };
        gate.replace_lease(Some(fresh));
        prop_assert_eq!(gate.existing_count(), existing_ids.len());
        prop_assert_eq!(gate.admit(candidate_id, expires), Ok(()));
        let empty_check: BTreeSet<u64> = existing_ids;
        for id in empty_check {
            prop_assert!(gate.is_existing(id));
        }
    }
}
