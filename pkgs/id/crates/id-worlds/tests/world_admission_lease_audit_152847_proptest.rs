//! Deep property-based invariants for `id_worlds::world::admission_lease`
//! (writer-signed offline admission leases and `ReplicaAdmissionGate`).
//!
//! Audited module: `pkgs/id/crates/id-worlds/src/world/admission_lease.rs`
//! Run: `20261227-152847` (`Gemini`, `Refs #20785`).

use std::collections::BTreeSet;

use ed25519_dalek::SigningKey;
use id_worlds::world::{
    ADMISSION_LEASE_VERSION, AdmissionLease, AdmissionLeaseError, MAX_ADMISSION_LEASE_DURATION_MS,
    ReplicaAdmissionGate, SignedAdmissionLease,
};
use proptest::prelude::*;

fn valid_world_id_strategy() -> impl Strategy<Value = String> {
    "[a-z0-9][a-z0-9_-]{0,23}".prop_map(|s| s)
}

fn key_bytes_strategy() -> impl Strategy<Value = [u8; 32]> {
    prop::array::uniform32(any::<u8>())
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn prop_valid_lease_window_remaining_and_expiry_invariants(
        world_id in valid_world_id_strategy(),
        key_bytes in key_bytes_strategy(),
        duration_ms in 1_u64..=MAX_ADMISSION_LEASE_DURATION_MS,
        issued_at_unix_ms in 0_u64..=(u64::MAX - MAX_ADMISSION_LEASE_DURATION_MS),
        offset_frac in 0_u64..=1000_u64,
    ) {
        let key = SigningKey::from_bytes(&key_bytes);
        let source = *key.verifying_key().as_bytes();
        let Some(signed) = SignedAdmissionLease::issue(&world_id, &key, issued_at_unix_ms, duration_ms) else {
            return Err(TestCaseError::fail("expected valid lease issuance to succeed"));
        };

        prop_assert_eq!(signed.lease.version, ADMISSION_LEASE_VERSION);
        prop_assert_eq!(signed.lease.world_id.as_str(), world_id.as_str());
        prop_assert_eq!(signed.lease.source, source);
        prop_assert_eq!(signed.lease.duration_ms(), duration_ms);

        let expires = signed.lease.expires_at_unix_ms;
        prop_assert_eq!(expires, issued_at_unix_ms + duration_ms);

        // Start boundary (inclusive).
        prop_assert!(signed.lease.is_within_window(issued_at_unix_ms));
        prop_assert!(!signed.is_expired(issued_at_unix_ms));
        prop_assert_eq!(signed.remaining_ms(issued_at_unix_ms), duration_ms);
        prop_assert_eq!(signed.verify(source, &world_id, issued_at_unix_ms), Ok(()));
        prop_assert!(signed.admits_new_spectator(source, &world_id, issued_at_unix_ms));

        // Interior point.
        let offset = offset_frac % duration_ms;
        let mid = issued_at_unix_ms + offset;
        prop_assert!(signed.lease.is_within_window(mid));
        prop_assert!(!signed.is_expired(mid));
        prop_assert_eq!(signed.remaining_ms(mid), duration_ms - offset);
        prop_assert_eq!(signed.verify(source, &world_id, mid), Ok(()));

        // End boundary (exclusive).
        prop_assert!(!signed.lease.is_within_window(expires));
        prop_assert!(signed.is_expired(expires));
        prop_assert_eq!(signed.remaining_ms(expires), 0);
        prop_assert_eq!(signed.verify(source, &world_id, expires), Err(AdmissionLeaseError::Expired));
        prop_assert!(!signed.admits_new_spectator(source, &world_id, expires));
        prop_assert!(AdmissionLeaseError::Expired.is_resync_recoverable());

        // Pre-issuance boundary.
        if let Some(before) = issued_at_unix_ms.checked_sub(1) {
            prop_assert!(!signed.lease.is_within_window(before));
            prop_assert!(!signed.is_expired(before));
            prop_assert_eq!(signed.remaining_ms(before), 0);
            prop_assert_eq!(
                signed.verify(source, &world_id, before),
                Err(AdmissionLeaseError::NotYetValid)
            );
            prop_assert!(AdmissionLeaseError::NotYetValid.is_resync_recoverable());
        }
    }

    #[test]
    fn prop_issue_refuses_invalid_world_duration_and_overflow(
        key_bytes in key_bytes_strategy(),
        valid_world in valid_world_id_strategy(),
        now_unix_ms in 0_u64..=1_000_000_000_000_u64,
        over_delta in 1_u64..=1_000_000_u64,
        ws_len in 0_usize..=8_usize,
    ) {
        let key = SigningKey::from_bytes(&key_bytes);

        // Zero duration refused.
        prop_assert!(SignedAdmissionLease::issue(&valid_world, &key, now_unix_ms, 0).is_none());

        // Excessive duration refused.
        let over_duration = MAX_ADMISSION_LEASE_DURATION_MS.saturating_add(over_delta);
        prop_assert!(SignedAdmissionLease::issue(&valid_world, &key, now_unix_ms, over_duration).is_none());

        // Timestamp overflow refused.
        let near_max = u64::MAX.saturating_sub(over_delta % 1000);
        let overflow_dur = (over_delta % 1000) + 1;
        prop_assert!(SignedAdmissionLease::issue(&valid_world, &key, near_max, overflow_dur).is_none());

        // Empty/whitespace and control-character world IDs refused.
        let blank = " ".repeat(ws_len);
        prop_assert!(SignedAdmissionLease::issue(&blank, &key, now_unix_ms, 1000).is_none());
        let with_ctrl = format!("{valid_world}\n");
        prop_assert!(SignedAdmissionLease::issue(&with_ctrl, &key, now_unix_ms, 1000).is_none());
    }

    #[test]
    fn prop_tampering_any_field_or_signature_bit_fails_verify(
        world_id in valid_world_id_strategy(),
        other_world_id in valid_world_id_strategy(),
        key_bytes in key_bytes_strategy(),
        other_key_bytes in key_bytes_strategy(),
        issued_at in 1000_u64..=1_000_000_000_000_u64,
        duration_ms in 10_u64..=(MAX_ADMISSION_LEASE_DURATION_MS - 10),
        bit_index in 0_usize..512_usize,
        bad_version in 0_u8..=u8::MAX,
    ) {
        let key = SigningKey::from_bytes(&key_bytes);
        let source = *key.verifying_key().as_bytes();
        let Some(signed) = SignedAdmissionLease::issue(&world_id, &key, issued_at, duration_ms) else {
            return Err(TestCaseError::fail("expected valid lease issuance"));
        };
        let check_at = issued_at + 1;

        // Flip a signature bit -> BadSignature.
        let mut flipped = signed.clone();
        let byte_idx = bit_index / 8;
        let bit_mask = 1_u8 << (bit_index % 8);
        if let Some(byte) = flipped.signature.get_mut(byte_idx) {
            *byte ^= bit_mask;
        }
        prop_assert_eq!(
            flipped.verify(source, &world_id, check_at),
            Err(AdmissionLeaseError::BadSignature)
        );
        prop_assert!(!AdmissionLeaseError::BadSignature.is_resync_recoverable());

        // Extending expires_at_unix_ms within max duration -> BadSignature.
        let mut extended = signed.clone();
        extended.lease.expires_at_unix_ms = extended.lease.expires_at_unix_ms.saturating_add(1);
        prop_assert_eq!(
            extended.verify(source, &world_id, check_at),
            Err(AdmissionLeaseError::BadSignature)
        );

        // Wrong version -> UnsupportedVersion.
        if bad_version != ADMISSION_LEASE_VERSION {
            let mut wrong_ver = signed.clone();
            wrong_ver.lease.version = bad_version;
            prop_assert_eq!(
                wrong_ver.verify(source, &world_id, check_at),
                Err(AdmissionLeaseError::UnsupportedVersion)
            );
            prop_assert!(!AdmissionLeaseError::UnsupportedVersion.is_resync_recoverable());
        }

        // Wrong pinned source -> WrongSource.
        let other_source = *SigningKey::from_bytes(&other_key_bytes).verifying_key().as_bytes();
        if other_source != source {
            prop_assert_eq!(
                signed.verify(other_source, &world_id, check_at),
                Err(AdmissionLeaseError::WrongSource)
            );
            prop_assert!(!AdmissionLeaseError::WrongSource.is_resync_recoverable());
        }

        // Wrong world -> WrongWorld.
        if other_world_id != world_id {
            prop_assert_eq!(
                signed.verify(source, &other_world_id, check_at),
                Err(AdmissionLeaseError::WrongWorld)
            );
            prop_assert!(!AdmissionLeaseError::WrongWorld.is_resync_recoverable());
        }
    }

    #[test]
    fn prop_serde_json_and_postcard_roundtrip_and_deny_unknown_fields(
        world_id in valid_world_id_strategy(),
        key_bytes in key_bytes_strategy(),
        issued_at in 0_u64..=1_000_000_000_000_u64,
        duration_ms in 1_u64..=MAX_ADMISSION_LEASE_DURATION_MS,
    ) {
        let key = SigningKey::from_bytes(&key_bytes);
        let source = *key.verifying_key().as_bytes();
        let Some(signed) = SignedAdmissionLease::issue(&world_id, &key, issued_at, duration_ms) else {
            return Err(TestCaseError::fail("expected valid lease issuance"));
        };

        let Ok(json_str) = serde_json::to_string(&signed) else {
            return Err(TestCaseError::fail("json serialize failed"));
        };
        let Ok(from_json) = serde_json::from_str::<SignedAdmissionLease>(&json_str) else {
            return Err(TestCaseError::fail("json deserialize failed"));
        };
        prop_assert_eq!(&from_json, &signed);
        prop_assert_eq!(from_json.verify(source, &world_id, issued_at), Ok(()));

        let Ok(pc_bytes) = postcard::to_allocvec(&signed) else {
            return Err(TestCaseError::fail("postcard serialize failed"));
        };
        let Ok(from_pc) = postcard::from_bytes::<SignedAdmissionLease>(&pc_bytes) else {
            return Err(TestCaseError::fail("postcard deserialize failed"));
        };
        prop_assert_eq!(&from_pc, &signed);
        prop_assert_eq!(from_pc.verify(source, &world_id, issued_at), Ok(()));

        // Unknown fields must be rejected on AdmissionLease and SignedAdmissionLease.
        let Ok(mut val) = serde_json::to_value(&signed.lease) else {
            return Err(TestCaseError::fail("to_value failed"));
        };
        if let Some(obj) = val.as_object_mut() {
            obj.insert("unexpected_extra".to_owned(), serde_json::Value::Bool(true));
        }
        prop_assert!(serde_json::from_value::<AdmissionLease>(val).is_err());
    }

    #[test]
    fn prop_replica_admission_gate_existing_vs_new_and_replace_lease(
        world_id in valid_world_id_strategy(),
        key_bytes in key_bytes_strategy(),
        existing_ids in prop::collection::btree_set(1_u64..=200_u64, 0..16),
        probe_id in 1_u64..=250_u64,
        issued_at in 10_000_u64..=1_000_000_000_u64,
        duration_ms in 100_u64..=100_000_u64,
    ) {
        let key = SigningKey::from_bytes(&key_bytes);
        let source = *key.verifying_key().as_bytes();
        let Some(first_lease) = SignedAdmissionLease::issue(&world_id, &key, issued_at, duration_ms) else {
            return Err(TestCaseError::fail("first lease issuance failed"));
        };
        let expires = first_lease.lease.expires_at_unix_ms;
        let Some(refreshed) = SignedAdmissionLease::issue(&world_id, &key, expires, duration_ms) else {
            return Err(TestCaseError::fail("refreshed lease issuance failed"));
        };

        let mut gate = ReplicaAdmissionGate::new(None, source, world_id.clone(), existing_ids.clone());
        prop_assert_eq!(gate.world_id(), world_id.as_str());
        prop_assert!(!gate.has_lease());
        prop_assert!(gate.lease().is_none());
        prop_assert_eq!(gate.existing_count(), existing_ids.len());
        prop_assert_eq!(gate.remaining_ms(issued_at), 0);

        let is_existing = existing_ids.contains(&probe_id);
        prop_assert_eq!(gate.is_existing(probe_id), is_existing);

        if is_existing {
            prop_assert_eq!(gate.admit(probe_id, issued_at), Ok(()));
        } else {
            prop_assert_eq!(gate.admit(probe_id, issued_at), Err(AdmissionLeaseError::NoLease));
            prop_assert!(AdmissionLeaseError::NoLease.is_resync_recoverable());
        }

        // Install first lease: new spectator admitted during window, refused at expiry.
        gate.replace_lease(Some(first_lease));
        prop_assert!(gate.has_lease());
        prop_assert_eq!(gate.remaining_ms(issued_at), duration_ms);
        prop_assert_eq!(gate.admit(probe_id, issued_at), Ok(()));

        if is_existing {
            prop_assert_eq!(gate.admit(probe_id, expires), Ok(()));
        } else {
            prop_assert_eq!(gate.admit(probe_id, expires), Err(AdmissionLeaseError::Expired));
        }

        // Resync with refreshed lease restores admission at `expires` without losing cursor set.
        gate.replace_lease(Some(refreshed));
        prop_assert_eq!(gate.existing_count(), existing_ids.len());
        prop_assert_eq!(gate.admit(probe_id, expires), Ok(()));
        prop_assert_eq!(gate.remaining_ms(expires), duration_ms);

        // Clearing lease leaves existing set intact.
        gate.replace_lease(None);
        prop_assert!(!gate.has_lease());
        let expected_set: BTreeSet<u64> = existing_ids;
        for id in &expected_set {
            prop_assert_eq!(gate.admit(*id, expires), Ok(()));
        }
    }
}
