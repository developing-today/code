//! Cross-module property-based tests for `b01_key_lifecycle`, `b02_key_revocation`,
//! and `b03_replay_guard` (`id-sync` federation admission pipeline).
//!
//! Verifies end-to-end invariants across key enrollment/rotation, immediate
//! revocation/quarantine and re-attestation, and replay/freshness enforcement.
//! The federation roots deliberately do not declare slice modules (slice 9110-02),
//! so this test includes the slice files by path matching `federation_b01..b03.rs`.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

#[path = "../src/federation/slices/b01_key_lifecycle.rs"]
mod b01_key_lifecycle;

#[path = "../src/federation/slices/b02_key_revocation.rs"]
mod b02_key_revocation;

#[path = "../src/federation/slices/b03_replay_guard.rs"]
mod b03_replay_guard;

use b01_key_lifecycle::{KeyLineage, LifecycleError};
use b02_key_revocation::{
    AffectCause, Decision, DenyReason, HistoricalValidity, RecordStatus, RevalidationEvidence,
    RevalidationMethod, RevocationError, RevocationReason, RevocationRecord, RevocationRegistry,
    RevocationSubject,
};
use b03_replay_guard::{FreshnessWindow, PresentedEvent, ReplayError, ReplayGuard};
use ed25519_dalek::{Signer, SigningKey};
use proptest::prelude::*;
use sha2::{Digest, Sha256};

fn sha256_bytes(parts: &[&[u8]]) -> [u8; 32] {
    let mut hasher = Sha256::new();
    for part in parts {
        hasher.update(part);
    }
    hasher.finalize().into()
}

fn non_zero_digest(parts: &[&[u8]]) -> [u8; 32] {
    let mut out = sha256_bytes(parts);
    if out == [0u8; 32] {
        out[0] = 1;
    }
    out
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    /// Rotating a key preserves attribution for prior-generation signatures within
    /// the overlap window, and revoking generation 1 immediately blocks new gen-1
    /// admissions while leaving generation 2 and replay admission unaffected.
    #[test]
    fn prop_rotation_preserves_prior_attribution_and_revocation_isolates_generations(
        seed1 in any::<[u8; 32]>(),
        seed2 in any::<[u8; 32]>(),
        enroll_at in 100u64..10_000,
        rotate_delta in 1u64..1_000,
        overlap in 10u64..500,
        payload in prop::collection::vec(any::<u8>(), 1..128),
    ) {
        prop_assume!(seed1 != seed2);
        let sk1 = SigningKey::from_bytes(&seed1);
        let vk1 = sk1.verifying_key().to_bytes();
        let sk2 = SigningKey::from_bytes(&seed2);
        let vk2 = sk2.verifying_key().to_bytes();
        prop_assume!(vk1 != vk2);

        let rotate_at = enroll_at + rotate_delta;
        let overlap_at = rotate_at + (overlap / 2);

        let mut lineage = KeyLineage::new();
        prop_assert_eq!(lineage.enroll(vk1, enroll_at), Ok(1));
        prop_assert_eq!(lineage.rotate(vk2, rotate_at, overlap), Ok(2));

        // Both gen-1 (within overlap) and gen-2 verify and attribute to exact generations.
        let sig1 = sk1.sign(&payload).to_bytes();
        let sig2 = sk2.sign(&payload).to_bytes();
        let attr1 = lineage.verify_at(&vk1, &payload, &sig1, overlap_at).unwrap();
        let attr2 = lineage.verify_at(&vk2, &payload, &sig2, overlap_at).unwrap();
        prop_assert_eq!(attr1.generation, 1);
        prop_assert_eq!(attr2.generation, 2);
        prop_assert_ne!(attr1.fingerprint, attr2.fingerprint);

        // Past the overlap window, gen-1 can no longer sign new events.
        let after_overlap = rotate_at.saturating_add(overlap);
        prop_assert!(matches!(
            lineage.verify_at(&vk1, &payload, &sig1, after_overlap),
            Err(LifecycleError::KeyNotValidAtTime { generation: 1, .. })
        ), "expected Err(KeyNotValidAtTime)");

        // Revoking gen-1 blocks gen-1 immediately while gen-2 stays allowed and replay-admitted.
        let mut rev = RevocationRegistry::new();
        let rev_rec = RevocationRecord {
            record_id: "rev-gen1".to_string(),
            subject: RevocationSubject::Key(vk1),
            effective_from: rotate_at,
            effective_until: None,
            reason: RevocationReason::KeyCompromise,
            recorded_at: overlap_at,
        };
        rev.apply_revocation(rev_rec).unwrap();
        prop_assert_eq!(
            rev.admission_decision(&vk1, "peer-a", overlap_at),
            Decision::Deny(DenyReason::RevokedKey)
        );
        prop_assert_eq!(
            rev.relay_decision(&vk1, "peer-a", overlap_at),
            Decision::Deny(DenyReason::RevokedKey)
        );
        prop_assert_eq!(
            rev.admission_decision(&vk2, "peer-a", overlap_at),
            Decision::Allow
        );

        let mut guard = ReplayGuard::new(
            FreshnessWindow {
                max_age: 600,
                max_future_skew: 60,
            },
            16,
        );
        let event_id = non_zero_digest(&[&vk2, &sig2, &overlap_at.to_be_bytes()]);
        let payload_digest = sha256_bytes(&[&payload]);
        let presented = PresentedEvent {
            event_id,
            payload_digest,
            issued_at: overlap_at,
        };
        let accepted = guard.admit(presented, overlap_at).unwrap();
        prop_assert_eq!(accepted.event_id, event_id);
        prop_assert_eq!(accepted.payload_digest, payload_digest);
    }

    /// Retroactive revocation partitions previously accepted records into `Flagged`
    /// (admitted before `effective_from`) and `Quarantined` (admitted at or after
    /// `effective_from`), preserves `signed_bytes` and `admission_evidence`, and
    /// clears cleanly via re-attestation under an unrevoked rotated key.
    #[test]
    fn prop_retroactive_revocation_quarantines_and_reattests_under_rotated_key(
        seed1 in any::<[u8; 32]>(),
        seed2 in any::<[u8; 32]>(),
        t_early in 100u64..1_000,
        delta_eff in 1u64..500,
        delta_late in 0u64..500,
        policy_ver in 1u64..100,
        bytes_early in prop::collection::vec(any::<u8>(), 1..64),
        bytes_late in prop::collection::vec(any::<u8>(), 1..64),
    ) {
        prop_assume!(seed1 != seed2);
        let sk1 = SigningKey::from_bytes(&seed1);
        let vk1 = sk1.verifying_key().to_bytes();
        let sk2 = SigningKey::from_bytes(&seed2);
        let vk2 = sk2.verifying_key().to_bytes();
        prop_assume!(vk1 != vk2);

        let effective_from = t_early + delta_eff;
        let t_late = effective_from + delta_late;
        let t_revoke = t_late + 10;

        let mut rev = RevocationRegistry::new();
        rev.admit(
            "rec-early".to_string(),
            vk1,
            "peer-1".to_string(),
            t_early,
            policy_ver,
            Some(t_early),
            bytes_early.clone(),
        )
        .unwrap();
        rev.admit(
            "rec-late".to_string(),
            vk1,
            "peer-1".to_string(),
            t_late,
            policy_ver,
            Some(t_late),
            bytes_late.clone(),
        )
        .unwrap();

        let affected = rev
            .apply_revocation(RevocationRecord {
                record_id: "rev-1".to_string(),
                subject: RevocationSubject::Key(vk1),
                effective_from,
                effective_until: None,
                reason: RevocationReason::KeyCompromise,
                recorded_at: t_revoke,
            })
            .unwrap();
        prop_assert_eq!(affected, vec!["rec-early".to_string(), "rec-late".to_string()]);

        let r_early = rev.find_record("rec-early").unwrap();
        prop_assert_eq!(r_early.signed_bytes, bytes_early);
        prop_assert_eq!(r_early.admission_evidence.policy_version, policy_ver);
        prop_assert_eq!(r_early.status.historical_validity(), HistoricalValidity::Indeterminate);
        prop_assert!(r_early.status.is_releasable());
        prop_assert!(matches!(
            r_early.status,
            RecordStatus::Flagged {
                cause: AffectCause::AdmittedBeforeRevocation,
                ..
            }
        ), "expected AdmittedBeforeRevocation");

        let r_late = rev.find_record("rec-late").unwrap();
        prop_assert_eq!(r_late.signed_bytes, bytes_late);
        prop_assert_eq!(r_late.admission_evidence.policy_version, policy_ver);
        prop_assert_eq!(r_late.status.historical_validity(), HistoricalValidity::Indeterminate);
        prop_assert!(!r_late.status.is_releasable());
        prop_assert!(matches!(
            r_late.status,
            RecordStatus::Quarantined {
                cause: AffectCause::AdmittedUnderRevocation,
                ..
            }
        ), "expected AdmittedUnderRevocation");

        // Re-attestation under the unrevoked rotated key clears quarantine without modifying bytes.
        let reattest_sig = sk2.sign(&bytes_late).to_bytes();
        let method = rev
            .revalidate(
                "rec-late",
                &RevalidationEvidence::Reattested {
                    key: vk2,
                    signature: reattest_sig,
                },
                t_revoke + 1,
            )
            .unwrap();
        prop_assert_eq!(method, RevalidationMethod::Reattestation);
        let cleared = rev.find_record("rec-late").unwrap();
        prop_assert!(cleared.status.is_releasable());
        prop_assert_eq!(cleared.status.historical_validity(), HistoricalValidity::Valid);
        prop_assert_eq!(cleared.signed_bytes, bytes_late);
    }

    /// ReplayGuard distinguishes identical payloads with distinct event IDs, rejects
    /// replays and binding conflicts, enforces freshness expiry, and fails closed on
    /// clock regression without mutating ledger state.
    #[test]
    fn prop_replay_guard_separates_event_id_from_payload_and_enforces_freshness(
        id_a in any::<[u8; 32]>(),
        id_b in any::<[u8; 32]>(),
        payload_digest in any::<[u8; 32]>(),
        alt_payload in any::<[u8; 32]>(),
        issued_at in 1_000u64..100_000,
        max_age in 10u64..1_000,
        max_future_skew in 0u64..100,
    ) {
        prop_assume!(id_a != [0u8; 32] && id_b != [0u8; 32] && id_a != id_b);
        prop_assume!(payload_digest != alt_payload);

        let window = FreshnessWindow {
            max_age,
            max_future_skew,
        };
        let mut guard = ReplayGuard::new(window, 8);

        let ev_a = PresentedEvent {
            event_id: id_a,
            payload_digest,
            issued_at,
        };
        let ev_b = PresentedEvent {
            event_id: id_b,
            payload_digest,
            issued_at,
        };

        // Two distinct event IDs carrying identical payload bytes both admit cleanly.
        prop_assert!(guard.admit(ev_a, issued_at).is_ok());
        prop_assert!(guard.admit(ev_b, issued_at).is_ok());
        prop_assert_eq!(guard.ledger_len(), 2);

        // Re-presenting ev_a is Replay; reusing id_a with alt_payload is BindingConflict.
        prop_assert!(matches!(
            guard.admit(ev_a, issued_at),
            Err(ReplayError::Replay { event_id, .. }) if event_id == id_a
        ), "expected Err(Replay)");
        let conflict = PresentedEvent {
            event_id: id_a,
            payload_digest: alt_payload,
            issued_at,
        };
        prop_assert!(matches!(
            guard.admit(conflict, issued_at),
            Err(ReplayError::BindingConflict { event_id, .. }) if event_id == id_a
        ), "expected Err(BindingConflict)");

        // Regressing the clock fails closed without mutating ledger_len.
        let len_before = guard.ledger_len();
        prop_assert!(matches!(
            guard.admit(ev_b, issued_at - 1),
            Err(ReplayError::ClockRegressed { .. })
        ), "expected Err(ClockRegressed)");
        prop_assert_eq!(guard.ledger_len(), len_before);

        // Advancing past fresh_until rejects ev_a as Expired rather than re-admitting.
        let expired_now = window.fresh_until(issued_at).saturating_add(1);
        prop_assert!(matches!(
            guard.admit(ev_a, expired_now),
            Err(ReplayError::Expired { .. })
        ), "expected Err(Expired)");
    }

    /// Boundary arithmetic (`u64::MAX` overlap/freshness), null event IDs, and
    /// inverted revocation intervals fail closed without panicking.
    #[test]
    fn prop_boundary_saturation_and_inverted_interval_fail_closed(
        seed1 in any::<[u8; 32]>(),
        seed2 in any::<[u8; 32]>(),
        from in 1u64..100_000,
        until_offset in 0u64..100,
    ) {
        prop_assume!(seed1 != seed2);
        let vk1 = SigningKey::from_bytes(&seed1).verifying_key().to_bytes();
        let vk2 = SigningKey::from_bytes(&seed2).verifying_key().to_bytes();
        prop_assume!(vk1 != vk2);

        let mut lineage = KeyLineage::new();
        lineage.enroll(vk1, u64::MAX - 5).unwrap();
        lineage.rotate(vk2, u64::MAX - 1, u64::MAX).unwrap();
        prop_assert_eq!(lineage.generations()[0].valid_until, Some(u64::MAX));

        let window = FreshnessWindow {
            max_age: u64::MAX,
            max_future_skew: u64::MAX,
        };
        prop_assert_eq!(window.fresh_until(u64::MAX - 10), u64::MAX);

        let mut guard = ReplayGuard::new(window, 4);
        prop_assert!(matches!(
            guard.admit(
                PresentedEvent {
                    event_id: [0u8; 32],
                    payload_digest: [1u8; 32],
                    issued_at: from,
                },
                from,
            ),
            Err(ReplayError::MalformedEnvelope { .. })
        ), "expected Err(MalformedEnvelope)");

        let until = from.saturating_sub(until_offset);
        let mut rev = RevocationRegistry::new();
        let bad = RevocationRecord {
            record_id: "bad-interval".to_string(),
            subject: RevocationSubject::Key(vk1),
            effective_from: from,
            effective_until: Some(until),
            reason: RevocationReason::AdministrativeDisable,
            recorded_at: from,
        };
        prop_assert!(!bad.interval_valid());
        prop_assert!(matches!(
            rev.apply_revocation(bad),
            Err(RevocationError::InvertedInterval { .. })
        ), "expected Err(InvertedInterval)");
    }
}
