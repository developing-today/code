//! Property-based tests for `id_sync::federation::slices::b01_key_lifecycle`
//! (slice B01, Refs #10183, Refs #9110).
//!
//! Covers enrollment/double-enrollment invariants, non-monotonic and duplicate
//! key rotation rejections, historical verification preservation across
//! rotations, overlap-window boundary attribution, bad-signature/unknown-key
//! fail-closed behavior, key fingerprint formatting, and observability
//! snapshot invariants.

use ed25519_dalek::{Signer, SigningKey};
use id_sync::federation::slices::b01_key_lifecycle::{
    Attribution, KeyLineage, KeyLineageSnapshot, LifecycleError,
};
use proptest::prelude::*;

proptest! {
    #[test]
    fn enroll_and_double_enroll_invariants(
        seed1 in any::<[u8; 32]>(),
        seed2 in any::<[u8; 32]>(),
        t1 in any::<u64>(),
        t2 in any::<u64>(),
    ) {
        let mut lineage = KeyLineage::new();
        prop_assert!(lineage.is_empty());
        prop_assert_eq!(lineage.len(), 0);
        prop_assert_eq!(lineage.current(), None);
        prop_assert_eq!(lineage.generation(0), None);
        prop_assert_eq!(lineage.generation(1), None);

        let k1 = SigningKey::from_bytes(&seed1).verifying_key().to_bytes();
        let k2 = SigningKey::from_bytes(&seed2).verifying_key().to_bytes();

        prop_assert_eq!(lineage.rotate(k1, t1, 10), Err(LifecycleError::NotEnrolled));
        prop_assert_eq!(lineage.enroll(k1, t1), Ok(1));
        prop_assert_eq!(lineage.enroll(k2, t2), Err(LifecycleError::AlreadyEnrolled));

        prop_assert!(!lineage.is_empty());
        prop_assert_eq!(lineage.len(), 1);

        let Some(g1) = lineage.generation(1) else {
            return Err(TestCaseError::fail("generation 1 must exist after enroll"));
        };
        prop_assert_eq!(g1.generation, 1);
        prop_assert_eq!(g1.verifying_key, k1);
        prop_assert_eq!(g1.valid_from, t1);
        prop_assert_eq!(g1.valid_until, None);
        prop_assert_eq!(g1.supersedes, None);
        prop_assert_eq!(g1.superseded_by, None);
        prop_assert!(g1.is_current());
        prop_assert!(!g1.is_expired_at(t1));
        prop_assert_eq!(g1.remaining_validity_at(t1), None);
        prop_assert_eq!(g1.fingerprint().len(), 64);
        prop_assert!(g1.fingerprint().bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')));
    }

    #[test]
    fn non_monotonic_and_duplicate_rotations_fail_closed_without_mutation(
        seed1 in any::<[u8; 32]>(),
        seed2 in any::<[u8; 32]>(),
        t_enroll in 1u64..1_000_000,
        back_delta in 0u64..1_000,
        fwd_delta in 1u64..1_000,
        overlap in 0u64..500,
    ) {
        let k1 = SigningKey::from_bytes(&seed1).verifying_key().to_bytes();
        let k2 = SigningKey::from_bytes(&seed2).verifying_key().to_bytes();
        prop_assume!(k1 != k2);

        let mut lineage = KeyLineage::new();
        let _ = lineage
            .enroll(k1, t_enroll)
            .map_err(|e| TestCaseError::fail(format!("enroll failed: {e}")))?;

        let bad_at = t_enroll.saturating_sub(back_delta);
        prop_assert_eq!(
            lineage.rotate(k2, bad_at, overlap),
            Err(LifecycleError::NonMonotonicRotation {
                current_from: t_enroll,
                at: bad_at,
            })
        );
        prop_assert_eq!(lineage.len(), 1);

        let good_at = t_enroll.saturating_add(fwd_delta);
        prop_assert_eq!(
            lineage.rotate(k1, good_at, overlap),
            Err(LifecycleError::DuplicateKey)
        );
        prop_assert_eq!(lineage.len(), 1);
    }

    #[test]
    fn rotation_preserves_historical_verification_and_enforces_overlap_cutoff(
        seed1 in any::<[u8; 32]>(),
        seed2 in any::<[u8; 32]>(),
        t_enroll in 10u64..100_000,
        rot_delta in 1u64..10_000,
        overlap in 1u64..10_000,
        msg in proptest::collection::vec(any::<u8>(), 0..64),
    ) {
        let sk1 = SigningKey::from_bytes(&seed1);
        let sk2 = SigningKey::from_bytes(&seed2);
        let pk1 = sk1.verifying_key().to_bytes();
        let pk2 = sk2.verifying_key().to_bytes();
        prop_assume!(pk1 != pk2);

        let mut lineage = KeyLineage::new();
        let _ = lineage
            .enroll(pk1, t_enroll)
            .map_err(|e| TestCaseError::fail(format!("enroll failed: {e}")))?;
        let t_rot = t_enroll.saturating_add(rot_delta);
        let gen2 = lineage
            .rotate(pk2, t_rot, overlap)
            .map_err(|e| TestCaseError::fail(format!("rotate failed: {e}")))?;
        prop_assert_eq!(gen2, 2);

        let sig1 = sk1.sign(&msg).to_bytes();
        let sig2 = sk2.sign(&msg).to_bytes();
        let cutoff = t_rot.saturating_add(overlap);

        // Historical event signed under gen 1 before rotation still verifies.
        let hist = lineage
            .verify_at(&pk1, &msg, &sig1, t_enroll)
            .map_err(|e| TestCaseError::fail(format!("historical verify failed: {e}")))?;
        let Some(g1) = lineage.generation(1) else {
            return Err(TestCaseError::fail("generation 1 missing"));
        };
        prop_assert_eq!(
            hist,
            Attribution {
                generation: 1,
                fingerprint: g1.fingerprint(),
            }
        );

        // During overlap [t_rot, cutoff), both gen 1 and gen 2 verify.
        let mid = t_rot;
        prop_assert!(lineage.verify_at(&pk1, &msg, &sig1, mid).is_ok());
        let g2_attr = lineage
            .verify_at(&pk2, &msg, &sig2, mid)
            .map_err(|e| TestCaseError::fail(format!("gen 2 verify failed: {e}")))?;
        prop_assert_eq!(g2_attr.generation, 2);

        // At and after cutoff, gen 1 is rejected with KeyNotValidAtTime; gen 2 still verifies.
        prop_assert_eq!(
            lineage.verify_at(&pk1, &msg, &sig1, cutoff),
            Err(LifecycleError::KeyNotValidAtTime {
                generation: 1,
                at: cutoff,
            })
        );
        prop_assert!(lineage.verify_at(&pk2, &msg, &sig2, cutoff).is_ok());

        // Before enrollment, gen 1 is not yet valid.
        let before = t_enroll.saturating_sub(1);
        prop_assert_eq!(
            lineage.verify_at(&pk1, &msg, &sig1, before),
            Err(LifecycleError::KeyNotValidAtTime {
                generation: 1,
                at: before,
            })
        );
    }

    #[test]
    fn unknown_key_and_bad_signature_fail_closed(
        seed1 in any::<[u8; 32]>(),
        seed_unknown in any::<[u8; 32]>(),
        t_enroll in 0u64..100_000,
        msg in proptest::collection::vec(any::<u8>(), 1..64),
        flip_idx in 0usize..64,
    ) {
        let sk1 = SigningKey::from_bytes(&seed1);
        let pk1 = sk1.verifying_key().to_bytes();
        let pk_unknown = SigningKey::from_bytes(&seed_unknown).verifying_key().to_bytes();
        prop_assume!(pk1 != pk_unknown);

        let mut lineage = KeyLineage::new();
        let _ = lineage
            .enroll(pk1, t_enroll)
            .map_err(|e| TestCaseError::fail(format!("enroll failed: {e}")))?;

        let mut bad_sig = sk1.sign(&msg).to_bytes();
        bad_sig[flip_idx] ^= 0x01;
        prop_assert_eq!(
            lineage.verify_at(&pk1, &msg, &bad_sig, t_enroll),
            Err(LifecycleError::BadSignature)
        );
        prop_assert_eq!(
            lineage.verify_at(&pk_unknown, &msg, &bad_sig, t_enroll),
            Err(LifecycleError::UnknownKey)
        );
    }

    #[test]
    fn snapshot_counts_match_generation_windows_across_timeline(
        t0 in 10u64..10_000,
        d1 in 1u64..5_000,
        d2 in 1u64..5_000,
        ov1 in 0u64..2_000,
        ov2 in 0u64..2_000,
        probe_offset in 0u64..15_000,
    ) {
        let k1 = SigningKey::from_bytes(&[1u8; 32]).verifying_key().to_bytes();
        let k2 = SigningKey::from_bytes(&[2u8; 32]).verifying_key().to_bytes();
        let k3 = SigningKey::from_bytes(&[3u8; 32]).verifying_key().to_bytes();

        let mut lineage = KeyLineage::new();
        let _ = lineage
            .enroll(k1, t0)
            .map_err(|e| TestCaseError::fail(format!("enroll failed: {e}")))?;
        let t1 = t0.saturating_add(d1);
        let _ = lineage
            .rotate(k2, t1, ov1)
            .map_err(|e| TestCaseError::fail(format!("rotate 1 failed: {e}")))?;
        let t2 = t1.saturating_add(d2);
        let _ = lineage
            .rotate(k3, t2, ov2)
            .map_err(|e| TestCaseError::fail(format!("rotate 2 failed: {e}")))?;

        let probe = t0.saturating_sub(5).saturating_add(probe_offset);
        let snap: KeyLineageSnapshot = lineage.snapshot_at(probe);
        let active = lineage.active_generations_at(probe);

        prop_assert_eq!(snap.total_generations, 3);
        prop_assert_eq!(snap.current_generation, Some(3));
        prop_assert_eq!(snap.active_at_count, active.len());
        prop_assert_eq!(snap.in_overlap_window, snap.overlapping_count > 0);
        prop_assert!(snap.overlapping_count <= snap.active_at_count);
        prop_assert!(snap.active_at_count + snap.expired_count <= snap.total_generations);
        if let Some(next_exp) = snap.next_expiry {
            prop_assert!(next_exp > probe);
        }
    }

    #[test]
    fn lifecycle_error_display_is_always_non_empty(
        a in any::<u64>(),
        b in any::<u64>(),
    ) {
        let errs = [
            LifecycleError::AlreadyEnrolled,
            LifecycleError::NotEnrolled,
            LifecycleError::DuplicateKey,
            LifecycleError::NonMonotonicRotation {
                current_from: a,
                at: b,
            },
            LifecycleError::UnknownKey,
            LifecycleError::KeyNotValidAtTime {
                generation: a,
                at: b,
            },
            LifecycleError::BadSignature,
        ];
        for err in errs {
            prop_assert!(!err.to_string().is_empty());
        }
    }
}
