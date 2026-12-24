//! Run 36 property-based tests for `federation::slices::b01_key_lifecycle`
//! and `federation::slices::b02_key_revocation` (Refs #4406).

use ed25519_dalek::{Signer, SigningKey};
use id_sync::federation::slices::b01_key_lifecycle::{
    KeyLineage, LifecycleError,
};
use id_sync::federation::slices::b02_key_revocation::{
    AffectCause, Decision, DenyReason, HistoricalValidity, RecordStatus,
    RevalidationEvidence, RevalidationMethod, RevocationError, RevocationReason,
    RevocationRecord, RevocationRegistry, RevocationSubject,
};
use proptest::prelude::*;

fn keypair_from_seed(seed: [u8; 32]) -> (SigningKey, [u8; 32]) {
    let sk = SigningKey::from_bytes(&seed);
    let vk = sk.verifying_key().to_bytes();
    (sk, vk)
}

fn sign_bytes(sk: &SigningKey, msg: &[u8]) -> [u8; 64] {
    sk.sign(msg).to_bytes()
}

fn arb_reason() -> impl Strategy<Value = RevocationReason> {
    prop_oneof![
        Just(RevocationReason::KeyCompromise),
        Just(RevocationReason::PeerCompromise),
        Just(RevocationReason::AdministrativeDisable),
    ]
}

proptest! {
    /// B01: Enrolling and rotating across a chain preserves historical
    /// verification & attribution for prior generations, enforces strictly
    /// monotonic rotation times, and rejects duplicate keys.
    #[test]
    fn prop_b01_rotation_preserves_history_and_monotonic_chain(
        s1 in any::<[u8; 32]>(),
        s2 in any::<[u8; 32]>(),
        s3 in any::<[u8; 32]>(),
        t0 in 1u64..10_000,
        d1 in 1u64..5_000,
        d2 in 1u64..5_000,
        overlap1 in 0u64..2_000,
        overlap2 in 0u64..2_000,
        msg1 in prop::collection::vec(any::<u8>(), 0..64),
        msg2 in prop::collection::vec(any::<u8>(), 0..64),
    ) {
        let (sk1, vk1) = keypair_from_seed(s1);
        let (sk2, vk2) = keypair_from_seed(s2);
        let (_sk3, vk3) = keypair_from_seed(s3);
        prop_assume!(vk1 != vk2 && vk2 != vk3 && vk1 != vk3);

        let mut lineage = KeyLineage::new();
        prop_assert!(lineage.current().is_none());
        prop_assert_eq!(
            lineage.rotate(vk1, t0, overlap1),
            Err(LifecycleError::NotEnrolled)
        );

        prop_assert_eq!(lineage.enroll(vk1, t0), Ok(1));
        prop_assert_eq!(lineage.enroll(vk2, t0 + 1), Err(LifecycleError::AlreadyEnrolled));

        let t1 = t0 + d1;
        let t2 = t1 + d2;

        // Non-monotonic rotation is rejected without mutating state.
        prop_assert_eq!(
            lineage.rotate(vk2, t0, overlap1),
            Err(LifecycleError::NonMonotonicRotation { current_from: t0, at: t0 })
        );
        // Duplicate key is rejected.
        prop_assert_eq!(
            lineage.rotate(vk1, t1, overlap1),
            Err(LifecycleError::DuplicateKey)
        );

        prop_assert_eq!(lineage.rotate(vk2, t1, overlap1), Ok(2));
        prop_assert_eq!(lineage.rotate(vk3, t2, overlap2), Ok(3));

        let gens = lineage.generations();
        prop_assert_eq!(gens.len(), 3);
        prop_assert_eq!(gens[0].generation, 1);
        prop_assert_eq!(gens[0].supersedes, None);
        prop_assert_eq!(gens[0].superseded_by, Some(2));
        prop_assert_eq!(gens[0].valid_until, Some(t1.saturating_add(overlap1)));
        prop_assert_eq!(gens[1].generation, 2);
        prop_assert_eq!(gens[1].supersedes, Some(1));
        prop_assert_eq!(gens[1].superseded_by, Some(3));
        prop_assert_eq!(gens[2].generation, 3);
        prop_assert_eq!(gens[2].supersedes, Some(2));
        prop_assert_eq!(gens[2].superseded_by, None);
        prop_assert_eq!(gens[2].valid_until, None);

        // Historical event signed under gen 1 at t0 still verifies after gen 2 & gen 3 rotations.
        let sig1 = sign_bytes(&sk1, &msg1);
        let attr1 = lineage.verify_at(&vk1, &msg1, &sig1, t0);
        prop_assert!(attr1.is_ok());
        if let Ok(a) = attr1 {
            prop_assert_eq!(a.generation, 1);
            prop_assert_eq!(a.fingerprint.clone(), gens[0].fingerprint());
            prop_assert_eq!(a.fingerprint.len(), 64);
        }

        // Gen 1 cannot sign at or after its overlap window ends.
        let expired_t = t1.saturating_add(overlap1);
        prop_assert_eq!(
            lineage.verify_at(&vk1, &msg1, &sig1, expired_t),
            Err(LifecycleError::KeyNotValidAtTime { generation: 1, at: expired_t })
        );
        // Gen 1 cannot sign before enrollment.
        prop_assert_eq!(
            lineage.verify_at(&vk1, &msg1, &sig1, t0 - 1),
            Err(LifecycleError::KeyNotValidAtTime { generation: 1, at: t0 - 1 })
        );

        // Gen 2 event signed at t1 verifies and attributes to gen 2.
        let sig2 = sign_bytes(&sk2, &msg2);
        let attr2 = lineage.verify_at(&vk2, &msg2, &sig2, t1);
        prop_assert!(attr2.is_ok());
        if let Ok(a) = attr2 {
            prop_assert_eq!(a.generation, 2);
            prop_assert_eq!(a.fingerprint, gens[1].fingerprint());
        }

        // Corrupting a signature byte yields BadSignature.
        let mut bad_sig = sig2;
        bad_sig[0] ^= 0x01;
        prop_assert_eq!(
            lineage.verify_at(&vk2, &msg2, &bad_sig, t1),
            Err(LifecycleError::BadSignature)
        );
    }

    /// B01: Overlap arithmetic saturates at u64::MAX without panicking, and
    /// `covers(u64::MAX)` is false when `valid_until == Some(u64::MAX)`.
    #[test]
    fn prop_b01_overlap_saturation_no_panic(
        s1 in any::<[u8; 32]>(),
        s2 in any::<[u8; 32]>(),
        t0 in (u64::MAX - 10_000)..(u64::MAX - 10),
        step in 1u64..10,
        overlap in 100u64..u64::MAX,
    ) {
        let (_sk1, vk1) = keypair_from_seed(s1);
        let (_sk2, vk2) = keypair_from_seed(s2);
        prop_assume!(vk1 != vk2);

        let mut lineage = KeyLineage::new();
        prop_assert_eq!(lineage.enroll(vk1, t0), Ok(1));
        let t1 = t0 + step;
        prop_assert_eq!(lineage.rotate(vk2, t1, overlap), Ok(2));
        let gen1 = &lineage.generations()[0];
        prop_assert_eq!(gen1.valid_until, Some(u64::MAX));
        prop_assert!(gen1.covers(t0));
        prop_assert!(!gen1.covers(u64::MAX));
    }

    /// B02: RevocationRecord interval validation and half-open [from, until)
    /// coverage, plus admission/relay decision parity and key-before-peer
    /// denial precedence.
    #[test]
    fn prop_b02_interval_and_decision_precedence(
        key_seed in any::<[u8; 32]>(),
        other_seed in any::<[u8; 32]>(),
        from in 10u64..10_000,
        span in 1u64..5_000,
        probe in 0u64..20_000,
        reason in arb_reason(),
    ) {
        let (_sk, key) = keypair_from_seed(key_seed);
        let (_sk2, other_key) = keypair_from_seed(other_seed);
        prop_assume!(key != other_key);

        let until = from + span;
        let inverted = RevocationRecord {
            record_id: "inv".to_string(),
            subject: RevocationSubject::Key(key),
            effective_from: until,
            effective_until: Some(from),
            reason,
            recorded_at: from,
        };
        prop_assert!(!inverted.interval_valid());

        let mut reg = RevocationRegistry::new();
        prop_assert_eq!(
            reg.apply_revocation(inverted),
            Err(RevocationError::InvertedInterval { from: until, until: from })
        );

        let peer_rev = RevocationRecord {
            record_id: "rev-peer".to_string(),
            subject: RevocationSubject::Peer("peer-a".to_string()),
            effective_from: from,
            effective_until: Some(until),
            reason,
            recorded_at: from,
        };
        prop_assert!(peer_rev.interval_valid());
        prop_assert_eq!(peer_rev.covers(probe), probe >= from && probe < until);
        prop_assert!(reg.apply_revocation(peer_rev).is_ok());

        let key_rev = RevocationRecord {
            record_id: "rev-key".to_string(),
            subject: RevocationSubject::Key(key),
            effective_from: from,
            effective_until: Some(until),
            reason,
            recorded_at: from,
        };
        prop_assert!(reg.apply_revocation(key_rev).is_ok());

        // Admission and relay decisions are always identical.
        let d_both = reg.admission_decision(&key, "peer-a", probe);
        prop_assert_eq!(d_both, reg.relay_decision(&key, "peer-a", probe));
        if probe >= from && probe < until {
            // Key denial takes precedence when both key and peer are blocked.
            prop_assert_eq!(d_both, Decision::Deny(DenyReason::RevokedKey));
            prop_assert_eq!(
                reg.admission_decision(&other_key, "peer-a", probe),
                Decision::Deny(DenyReason::DisabledPeer)
            );
        } else {
            prop_assert_eq!(d_both, Decision::Allow);
        }
        // Unrelated key and peer are never blocked.
        prop_assert_eq!(reg.admission_decision(&other_key, "peer-b", probe), Decision::Allow);
    }

    /// B02: Sweeping already-accepted records flags pre-effective admissions,
    /// quarantines at/after-effective admissions, escalates Flagged -> Quarantined
    /// on wider revocations, preserves signed_bytes & admission_evidence untouched,
    /// and clears only on valid independent witness or unrevoked re-attestation.
    #[test]
    fn prop_b02_sweep_escalation_and_revalidation_invariants(
        key_seed in any::<[u8; 32]>(),
        attest_seed in any::<[u8; 32]>(),
        t_early in 10u64..1_000,
        gap1 in 1u64..1_000,
        gap2 in 1u64..1_000,
        policy_ver in any::<u64>(),
        claimed in prop::option::of(any::<u64>()),
        payload in prop::collection::vec(any::<u8>(), 1..64),
    ) {
        let (_sk, key) = keypair_from_seed(key_seed);
        let (attest_sk, attest_vk) = keypair_from_seed(attest_seed);
        prop_assume!(key != attest_vk);

        let t_late = t_early + gap1;
        let t_rev_first = t_late;
        let t_now = t_late + gap2;

        let mut reg = RevocationRegistry::new();
        prop_assert!(reg
            .admit(
                "rec-early".to_string(),
                key,
                "peer-1".to_string(),
                t_early,
                policy_ver,
                claimed,
                payload.clone(),
            )
            .is_ok());
        prop_assert!(reg
            .admit(
                "rec-late".to_string(),
                key,
                "peer-1".to_string(),
                t_late,
                policy_ver,
                claimed,
                payload.clone(),
            )
            .is_ok());

        // First revocation effective at t_rev_first (= t_late):
        // rec-early -> Flagged (still releasable, Indeterminate)
        // rec-late  -> Quarantined (not releasable, Indeterminate)
        let affected1 = reg.apply_revocation(RevocationRecord {
            record_id: "r1".to_string(),
            subject: RevocationSubject::Key(key),
            effective_from: t_rev_first,
            effective_until: None,
            reason: RevocationReason::KeyCompromise,
            recorded_at: t_now,
        });
        prop_assert_eq!(
            affected1,
            Ok(vec!["rec-early".to_string(), "rec-late".to_string()])
        );

        let early_rec = reg.find_record("rec-early");
        let late_rec = reg.find_record("rec-late");
        prop_assert!(early_rec.is_some() && late_rec.is_some());
        if let (Some(e), Some(l)) = (early_rec, late_rec) {
            prop_assert_eq!(
                e.status.clone(),
                RecordStatus::Flagged {
                    flagged_at: t_now,
                    cause: AffectCause::AdmittedBeforeRevocation,
                }
            );
            prop_assert!(e.status.is_releasable());
            prop_assert_eq!(e.status.historical_validity(), HistoricalValidity::Indeterminate);
            prop_assert_eq!(&e.signed_bytes, &payload);
            prop_assert_eq!(e.admission_evidence.policy_version, policy_ver);

            prop_assert_eq!(
                l.status.clone(),
                RecordStatus::Quarantined {
                    quarantined_at: t_now,
                    cause: AffectCause::AdmittedUnderRevocation,
                }
            );
            prop_assert!(!l.status.is_releasable());
            prop_assert_eq!(l.status.historical_validity(), HistoricalValidity::Indeterminate);
        }

        // Second wider revocation effective at t_early escalates rec-early from Flagged -> Quarantined.
        let affected2 = reg.apply_revocation(RevocationRecord {
            record_id: "r2".to_string(),
            subject: RevocationSubject::Key(key),
            effective_from: t_early,
            effective_until: None,
            reason: RevocationReason::KeyCompromise,
            recorded_at: t_now + 1,
        });
        prop_assert_eq!(affected2, Ok(vec!["rec-early".to_string()]));
        if let Some(e) = reg.find_record("rec-early") {
            prop_assert!(!e.status.is_releasable());
        }

        // Insufficient witness fails without changing status.
        prop_assert_eq!(
            reg.revalidate(
                "rec-early",
                &RevalidationEvidence::WitnessedGoodThrough { through: t_early - 1 },
                t_now + 2,
            ),
            Err(RevocationError::InsufficientWitness {
                through: t_early - 1,
                admitted_at: t_early,
            })
        );
        // Sufficient witness clears rec-early and preserves signed_bytes.
        prop_assert_eq!(
            reg.revalidate(
                "rec-early",
                &RevalidationEvidence::WitnessedGoodThrough { through: t_early },
                t_now + 2,
            ),
            Ok(RevalidationMethod::IndependentWitness)
        );
        // Re-validating an already Revalidated record is rejected.
        prop_assert_eq!(
            reg.revalidate(
                "rec-early",
                &RevalidationEvidence::WitnessedGoodThrough { through: t_early },
                t_now + 3,
            ),
            Err(RevocationError::NotEligibleForRevalidation("rec-early".to_string()))
        );

        // Re-attesting rec-late with a valid signature under an unrevoked key succeeds.
        let sig = sign_bytes(&attest_sk, &payload);
        prop_assert_eq!(
            reg.revalidate(
                "rec-late",
                &RevalidationEvidence::Reattested {
                    key: attest_vk,
                    signature: sig,
                },
                t_now + 2,
            ),
            Ok(RevalidationMethod::Reattestation)
        );
        if let Some(l) = reg.find_record("rec-late") {
            prop_assert!(l.status.is_releasable());
            prop_assert_eq!(l.status.historical_validity(), HistoricalValidity::Valid);
            prop_assert_eq!(&l.signed_bytes, &payload);
        }
    }
}
