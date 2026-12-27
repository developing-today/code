//! ABI.md drift audit (Run 117, 2026-12-27T02:03:55Z, base_sha 0be9176594cd): pure safe Rust
//! property-based test suite (`b01_key_lifecycle`, `b02_key_revocation`,
//! `b03_replay_guard`) with zero `unsafe` blocks, FFI exports, or Roc host shims;
//! zero drift against `pkgs/id/examples/roc-world/ABI.md` and
//! `pkgs/id/examples/roc-web-wasm/ABI.md`.
//! Refs #20792, Refs #20785
//! Cross-module property-based tests for `b01_key_lifecycle`, `b02_key_revocation`,
//! and `b03_replay_guard` (Run 26).
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ed25519_dalek::{Signer as _, SigningKey};
use id_sync::federation::slices::b01_key_lifecycle::{KeyLineage, LifecycleError};
use id_sync::federation::slices::b02_key_revocation::{
    Decision, DenyReason, RevocationReason, RevocationRecord, RevocationRegistry, RevocationSubject,
};
use id_sync::federation::slices::b03_replay_guard::{
    FreshnessWindow, PresentedEvent, ReplayError, ReplayGuard,
};
use proptest::prelude::*;

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    /// `KeyLineage` preserves historical attribution across rotation overlap
    /// windows, rejects non-monotonic rotations, and rejects duplicate keys.
    #[test]
    fn key_lineage_rotation_overlap_and_attribution(
        k1_seed in any::<[u8; 32]>(),
        k2_seed in any::<[u8; 32]>(),
        t0 in 100_u64..10_000_u64,
        dt in 10_u64..1_000_u64,
        overlap in 10_u64..500_u64,
        msg in prop::collection::vec(any::<u8>(), 1..64),
    ) {
        let k1 = SigningKey::from_bytes(&k1_seed);
        let k2 = SigningKey::from_bytes(&k2_seed);
        let vk1 = k1.verifying_key().to_bytes();
        let vk2 = k2.verifying_key().to_bytes();
        prop_assume!(vk1 != vk2);

        let mut lineage = KeyLineage::new();
        prop_assert_eq!(lineage.enroll(vk1, t0).unwrap(), 1);
        prop_assert_eq!(lineage.enroll(vk2, t0 + 1), Err(LifecycleError::AlreadyEnrolled));

        // Non-monotonic rotation (at <= t0) must fail.
        let matched = matches!(
            lineage.rotate(vk2, t0, overlap),
            Err(LifecycleError::NonMonotonicRotation { .. }));
        prop_assert!(matched);

        // Duplicate key rotation must fail.
        prop_assert_eq!(
            lineage.rotate(vk1, t0 + dt, overlap),
            Err(LifecycleError::DuplicateKey)
        );

        let t_rot = t0 + dt;
        prop_assert_eq!(lineage.rotate(vk2, t_rot, overlap).unwrap(), 2);
        prop_assert_eq!(lineage.generations().len(), 2);
        prop_assert_eq!(lineage.current().unwrap().generation, 2);

        // Both k1 (within overlap) and k2 (from t_rot) verify at t_rot.
        let sig1 = k1.sign(&msg).to_bytes();
        let sig2 = k2.sign(&msg).to_bytes();
        let attr1 = lineage.verify_at(&vk1, &msg, &sig1, t_rot).unwrap();
        let attr2 = lineage.verify_at(&vk2, &msg, &sig2, t_rot).unwrap();
        prop_assert_eq!(attr1.generation, 1);
        prop_assert_eq!(attr2.generation, 2);

        // After overlap ends, k1 is no longer valid at t_rot + overlap + 1.
        let after_overlap = t_rot + overlap + 1;
        let matched = matches!(
            lineage.verify_at(&vk1, &msg, &sig1, after_overlap),
            Err(LifecycleError::KeyNotValidAtTime { generation: 1, .. }));
        prop_assert!(matched);
    }

    /// `RevocationRecord::covers` enforces half-open `[effective_from, effective_until)`
    /// bounds, and `RevocationRegistry::admission_decision` denies revoked keys
    /// and disabled peers exactly within their effective windows.
    #[test]
    fn revocation_record_interval_and_registry_decisions(
        key_bytes in any::<[u8; 32]>(),
        other_key in any::<[u8; 32]>(),
        from in 100_u64..10_000_u64,
        span in 1_u64..2_000_u64,
        probe in 0_u64..15_000_u64,
    ) {
        prop_assume!(key_bytes != other_key);
        let until = from + span;
        let rec = RevocationRecord {
            record_id: "rev-1".to_owned(),
            subject: RevocationSubject::Key(key_bytes),
            effective_from: from,
            effective_until: Some(until),
            reason: RevocationReason::KeyCompromise,
            recorded_at: from,
        };
        prop_assert!(rec.interval_valid());
        let expected_covered = probe >= from && probe < until;
        prop_assert_eq!(rec.covers(probe), expected_covered);

        let mut reg = RevocationRegistry::new();
        reg.apply_revocation(rec).unwrap();

        let dec = reg.admission_decision(&key_bytes, "peer-a", probe);
        let expected_dec = if expected_covered {
            Decision::Deny(DenyReason::RevokedKey)
        } else {
            Decision::Allow
        };
        prop_assert_eq!(dec, expected_dec);
        prop_assert_eq!(
            reg.admission_decision(&other_key, "peer-a", probe),
            Decision::Allow
        );
    }

    /// `ReplayGuard` admits fresh events once, rejects replays and clock
    /// regressions fail-closed, and rejects all-zero event IDs as malformed.
    #[test]
    fn replay_guard_freshness_replay_and_clock_regression(
        event_id in any::<[u8; 32]>(),
        payload_digest in any::<[u8; 32]>(),
        issued_at in 1_000_u64..50_000_u64,
        max_age in 10_u64..500_u64,
        skew in 0_u64..100_u64,
    ) {
        prop_assume!(event_id != [0u8; 32]);
        let window = FreshnessWindow {
            max_age,
            max_future_skew: skew,
        };
        prop_assert_eq!(window.fresh_until(issued_at), issued_at.saturating_add(max_age));

        let mut guard = ReplayGuard::new(window, 64);

        // Zero event_id must fail as MalformedEnvelope.
        let malformed = PresentedEvent {
            event_id: [0u8; 32],
            payload_digest,
            issued_at,
        };
        let matched = matches!(
            guard.admit(malformed, issued_at),
            Err(ReplayError::MalformedEnvelope { .. }));
        prop_assert!(matched);

        let ev = PresentedEvent {
            event_id,
            payload_digest,
            issued_at,
        };
        prop_assert!(guard.admit(ev, issued_at).is_ok());
        prop_assert_eq!(guard.ledger_len(), 1);

        // Re-presenting the same event at the same logical time must fail.
        prop_assert!(guard.admit(ev, issued_at).is_err());

        // Clock regression (now < highest_now) must fail closed.
        let matched = matches!(
            guard.admit(ev, issued_at - 1),
            Err(ReplayError::ClockRegressed { .. }));
        prop_assert!(matched);
    }
}
