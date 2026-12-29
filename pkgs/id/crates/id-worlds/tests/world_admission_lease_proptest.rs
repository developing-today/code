//! Property-based tests for `id_worlds::world` writer-signed admission leases
//! and `ReplicaAdmissionGate` invariants (`src/world/admission_lease.rs`, F12.13, Refs #20785).

use std::collections::BTreeSet;

use ed25519_dalek::SigningKey;
use id_worlds::world::{
    ADMISSION_LEASE_VERSION, AdmissionLease, AdmissionLeaseError, MAX_ADMISSION_LEASE_DURATION_MS,
    ReplicaAdmissionGate, SignedAdmissionLease,
};
use proptest::prelude::*;

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    /// A freshly issued lease verifies strictly within the half-open window
    /// `[issued_at_unix_ms, expires_at_unix_ms)` and reports consistent
    /// `duration_ms`, `remaining_ms`, `is_within_window`, and `is_expired`.
    #[test]
    fn issued_lease_verifies_strictly_within_half_open_window(
        key_seed in any::<[u8; 32]>(),
        world_id in "[a-z][a-z0-9_-]{0,24}",
        issued in 1_u64..(u64::MAX - MAX_ADMISSION_LEASE_DURATION_MS - 10),
        duration in 1_u64..=MAX_ADMISSION_LEASE_DURATION_MS,
        offset_permille in 0_u64..=1000,
    ) {
        let key = SigningKey::from_bytes(&key_seed);
        let pinned = *key.verifying_key().as_bytes();
        let Some(signed) = SignedAdmissionLease::issue(&world_id, &key, issued, duration) else {
            return Err(TestCaseError::fail("issue returned None for valid parameters"));
        };

        let expires = issued + duration;
        prop_assert_eq!(signed.lease.version, ADMISSION_LEASE_VERSION);
        prop_assert_eq!(signed.lease.world_id.as_str(), world_id.as_str());
        prop_assert_eq!(signed.lease.source, pinned);
        prop_assert_eq!(signed.lease.duration_ms(), duration);

        // Strictly inside [issued, expires)
        let delta = ((u128::from(duration - 1) * u128::from(offset_permille)) / 1000) as u64;
        let t_in = issued + delta;
        prop_assert_eq!(signed.verify(pinned, &world_id, t_in), Ok(()));
        prop_assert!(signed.admits_new_spectator(pinned, &world_id, t_in));
        prop_assert!(signed.lease.is_within_window(t_in));
        prop_assert!(!signed.is_expired(t_in));
        prop_assert_eq!(signed.remaining_ms(t_in), expires - t_in);

        // Before issuance
        let t_before = issued - 1;
        prop_assert_eq!(
            signed.verify(pinned, &world_id, t_before),
            Err(AdmissionLeaseError::NotYetValid)
        );
        prop_assert!(!signed.admits_new_spectator(pinned, &world_id, t_before));
        prop_assert!(!signed.lease.is_within_window(t_before));
        prop_assert!(!signed.is_expired(t_before));
        prop_assert_eq!(signed.remaining_ms(t_before), 0);

        // At exact expiry (exclusive)
        prop_assert_eq!(
            signed.verify(pinned, &world_id, expires),
            Err(AdmissionLeaseError::Expired)
        );
        prop_assert!(!signed.admits_new_spectator(pinned, &world_id, expires));
        prop_assert!(!signed.lease.is_within_window(expires));
        prop_assert!(signed.is_expired(expires));
        prop_assert_eq!(signed.remaining_ms(expires), 0);
    }

    /// `SignedAdmissionLease::issue` refuses empty/whitespace/control-char world IDs,
    /// zero duration, durations exceeding `MAX_ADMISSION_LEASE_DURATION_MS`, and
    /// `u64` timestamp overflow.
    #[test]
    fn issue_rejects_invalid_inputs_and_overflow(
        key_seed in any::<[u8; 32]>(),
        extra_ms in 1_u64..=10_000_000,
        spaces in "[ \t]{0,8}",
    ) {
        let key = SigningKey::from_bytes(&key_seed);
        prop_assert!(SignedAdmissionLease::issue(&spaces, &key, 1_000, 1_000).is_none());
        prop_assert!(SignedAdmissionLease::issue("world\nnewline", &key, 1_000, 1_000).is_none());
        prop_assert!(SignedAdmissionLease::issue("world\0nul", &key, 1_000, 1_000).is_none());
        prop_assert!(SignedAdmissionLease::issue("valid-world", &key, 1_000, 0).is_none());
        prop_assert!(
            SignedAdmissionLease::issue(
                "valid-world",
                &key,
                1_000,
                MAX_ADMISSION_LEASE_DURATION_MS.saturating_add(extra_ms),
            )
            .is_none()
        );
        prop_assert!(
            SignedAdmissionLease::issue("valid-world", &key, u64::MAX - 5, 10).is_none()
        );
    }

    /// Verification enforces clause precedence and rejects tampering of version,
    /// pinned source, world ID, expiry extension, or any signature byte.
    #[test]
    fn verify_rejects_tampered_fields_and_signature_bytes(
        key_seed in any::<[u8; 32]>(),
        other_seed in any::<[u8; 32]>(),
        world_id in "[a-z][a-z0-9_-]{1,16}",
        issued in 1_000_u64..1_000_000_000,
        duration in 10_u64..(MAX_ADMISSION_LEASE_DURATION_MS - 10),
        sig_idx in 0_usize..64,
        xor_mask in 1_u8..=u8::MAX,
    ) {
        let key = SigningKey::from_bytes(&key_seed);
        let other_key = SigningKey::from_bytes(&other_seed);
        let pinned = *key.verifying_key().as_bytes();
        let other_pinned = *other_key.verifying_key().as_bytes();
        prop_assume!(pinned != other_pinned);

        let Some(signed) = SignedAdmissionLease::issue(&world_id, &key, issued, duration) else {
            return Err(TestCaseError::fail("issue failed"));
        };

        // Wrong version takes precedence
        let mut wrong_ver = signed.clone();
        wrong_ver.lease.version = ADMISSION_LEASE_VERSION.wrapping_add(1);
        prop_assert_eq!(
            wrong_ver.verify(pinned, &world_id, issued),
            Err(AdmissionLeaseError::UnsupportedVersion)
        );

        // Wrong pinned source
        prop_assert_eq!(
            signed.verify(other_pinned, &world_id, issued),
            Err(AdmissionLeaseError::WrongSource)
        );

        // Wrong world
        let other_world = format!("{world_id}-other");
        prop_assert_eq!(
            signed.verify(pinned, &other_world, issued),
            Err(AdmissionLeaseError::WrongWorld)
        );

        // Extending expires_at_unix_ms invalidates the signature
        let mut extended = signed.clone();
        extended.lease.expires_at_unix_ms += 1;
        prop_assert_eq!(
            extended.verify(pinned, &world_id, issued),
            Err(AdmissionLeaseError::BadSignature)
        );

        // Excessive duration refused before signature check
        let mut excessive = signed.clone();
        excessive.lease.expires_at_unix_ms = issued + MAX_ADMISSION_LEASE_DURATION_MS + 1;
        prop_assert_eq!(
            excessive.verify(pinned, &world_id, issued),
            Err(AdmissionLeaseError::ExcessiveDuration)
        );

        // Flipping any byte of the 64-byte Ed25519 signature fails verification
        let mut bad_sig = signed;
        bad_sig.signature[sig_idx] ^= xor_mask;
        prop_assert_eq!(
            bad_sig.verify(pinned, &world_id, issued),
            Err(AdmissionLeaseError::BadSignature)
        );
    }

    /// JSON serialization round-trips `SignedAdmissionLease` and `AdmissionLease`
    /// while `#[serde(deny_unknown_fields)]` rejects unexpected keys.
    #[test]
    fn serde_json_roundtrip_and_deny_unknown_fields(
        key_seed in any::<[u8; 32]>(),
        world_id in "[a-z][a-z0-9_-]{1,16}",
        issued in 0_u64..(u64::MAX - MAX_ADMISSION_LEASE_DURATION_MS),
        duration in 1_u64..=MAX_ADMISSION_LEASE_DURATION_MS,
    ) {
        let key = SigningKey::from_bytes(&key_seed);
        let pinned = *key.verifying_key().as_bytes();
        let Some(signed) = SignedAdmissionLease::issue(&world_id, &key, issued, duration) else {
            return Err(TestCaseError::fail("issue failed"));
        };

        let Ok(json) = serde_json::to_string(&signed) else {
            return Err(TestCaseError::fail("serialize SignedAdmissionLease failed"));
        };
        let Ok(decoded) = serde_json::from_str::<SignedAdmissionLease>(&json) else {
            return Err(TestCaseError::fail("deserialize SignedAdmissionLease failed"));
        };
        prop_assert_eq!(&decoded, &signed);
        prop_assert_eq!(decoded.verify(pinned, &world_id, issued), Ok(()));

        let Ok(mut val) = serde_json::to_value(&signed) else {
            return Err(TestCaseError::fail("to_value failed"));
        };
        if let Some(obj) = val.as_object_mut() {
            obj.insert("unexpected_extra".to_owned(), serde_json::Value::Bool(true));
        }
        prop_assert!(serde_json::from_value::<SignedAdmissionLease>(val).is_err());

        let Ok(mut lease_val) = serde_json::to_value(&signed.lease) else {
            return Err(TestCaseError::fail("lease to_value failed"));
        };
        if let Some(obj) = lease_val.as_object_mut() {
            obj.insert("unexpected_extra".to_owned(), serde_json::Value::Bool(true));
        }
        prop_assert!(serde_json::from_value::<AdmissionLease>(lease_val).is_err());
    }

    /// `ReplicaAdmissionGate` always admits participants present at the verified
    /// cursor regardless of lease state, gates new spectators on lease validity,
    /// and preserves cursor membership across `replace_lease`.
    #[test]
    fn replica_admission_gate_exempts_cursor_and_gates_new_spectators(
        key_seed in any::<[u8; 32]>(),
        world_id in "[a-z][a-z0-9_-]{1,16}",
        cursor_ids in prop::collection::btree_set(0_u64..512, 0..=16),
        probe_id in 0_u64..512,
        issued in 100_u64..10_000_000,
        duration in 10_u64..=3_600_000,
    ) {
        let key = SigningKey::from_bytes(&key_seed);
        let pinned = *key.verifying_key().as_bytes();
        let is_existing = cursor_ids.contains(&probe_id);

        let mut gate = ReplicaAdmissionGate::new(None, pinned, world_id.clone(), cursor_ids.clone());
        prop_assert_eq!(gate.world_id(), world_id.as_str());
        prop_assert!(!gate.has_lease());
        prop_assert!(gate.lease().is_none());
        prop_assert_eq!(gate.existing_count(), cursor_ids.len());
        prop_assert_eq!(gate.is_existing(probe_id), is_existing);
        prop_assert_eq!(gate.remaining_ms(issued), 0);

        if is_existing {
            prop_assert_eq!(gate.admit(probe_id, issued), Ok(()));
        } else {
            prop_assert_eq!(gate.admit(probe_id, issued), Err(AdmissionLeaseError::NoLease));
        }

        let Some(signed) = SignedAdmissionLease::issue(&world_id, &key, issued, duration) else {
            return Err(TestCaseError::fail("issue failed"));
        };
        gate.replace_lease(Some(signed));
        prop_assert!(gate.has_lease());
        prop_assert_eq!(gate.existing_count(), cursor_ids.len());
        prop_assert_eq!(gate.is_existing(probe_id), is_existing);
        prop_assert_eq!(gate.remaining_ms(issued), duration);
        prop_assert_eq!(gate.admit(probe_id, issued), Ok(()));

        // After expiry, existing participants remain admitted; new spectators stop
        let expired_at = issued + duration;
        prop_assert_eq!(gate.remaining_ms(expired_at), 0);
        if is_existing {
            prop_assert_eq!(gate.admit(probe_id, expired_at), Ok(()));
        } else {
            prop_assert_eq!(gate.admit(probe_id, expired_at), Err(AdmissionLeaseError::Expired));
        }
    }
}

#[test]
fn admission_lease_error_resync_recoverability_is_exact() {
    let recoverable = [
        AdmissionLeaseError::Expired,
        AdmissionLeaseError::NoLease,
        AdmissionLeaseError::NotYetValid,
    ];
    let non_recoverable = [
        AdmissionLeaseError::UnsupportedVersion,
        AdmissionLeaseError::WrongSource,
        AdmissionLeaseError::WrongWorld,
        AdmissionLeaseError::BadSignature,
        AdmissionLeaseError::ExcessiveDuration,
    ];
    for err in recoverable {
        assert!(err.is_resync_recoverable());
    }
    for err in non_recoverable {
        assert!(!err.is_resync_recoverable());
    }
    // Ensure BTreeSet import stays exercised even when only non-proptest runs.
    let _empty: BTreeSet<u64> = BTreeSet::new();
}
