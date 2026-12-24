//! Property-based tests for B02 key/peer revocation and quarantine
//! (`b02_key_revocation.rs`).
//!
//! Verifies revocation interval bounds, admission/relay parity, retroactive
//! flagging vs. quarantine sweep, monotonic escalation from `Flagged` to
//! `Quarantined`, preservation of `signed_bytes` and `admission_evidence`,
//! and explicit revalidation via independent witnesses and Ed25519
//! re-attestation.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, missing_docs)]

#[path = "../src/federation/slices/b02_key_revocation.rs"]
mod b02_key_revocation;

use b02_key_revocation::{
    AffectCause, Decision, DenyReason, HistoricalValidity, RecordStatus, RevalidationEvidence,
    RevalidationMethod, RevocationError, RevocationReason, RevocationRecord, RevocationRegistry,
    RevocationSubject,
};
use ed25519_dalek::{Signer, SigningKey};
use proptest::prelude::*;

fn reason_strategy() -> impl Strategy<Value = RevocationReason> {
    prop_oneof![
        Just(RevocationReason::KeyCompromise),
        Just(RevocationReason::PeerCompromise),
        Just(RevocationReason::AdministrativeDisable),
    ]
}

fn keypair(seed: [u8; 32]) -> (SigningKey, [u8; 32]) {
    let sk = SigningKey::from_bytes(&seed);
    let vk = sk.verifying_key().to_bytes();
    (sk, vk)
}

proptest! {
    #[test]
    fn revocation_interval_validity_and_covers_half_open_bounds(
        from in 0u64..10_000,
        until in prop::option::of(0u64..10_000),
        probe in 0u64..10_000,
        reason in reason_strategy(),
        key in any::<[u8; 32]>(),
    ) {
        let rec = RevocationRecord {
            record_id: "rev-1".to_string(),
            subject: RevocationSubject::Key(key),
            effective_from: from,
            effective_until: until,
            reason,
            recorded_at: from,
        };
        let expected_valid = until.map_or(true, |u| from < u);
        prop_assert_eq!(rec.interval_valid(), expected_valid);

        let expected_covers = probe >= from && until.map_or(true, |u| probe < u);
        prop_assert_eq!(rec.covers(probe), expected_covers);

        // Inverted intervals are rejected by apply_revocation without mutating state.
        if !expected_valid {
            let mut reg = RevocationRegistry::new();
            let err = reg.apply_revocation(rec).unwrap_err();
            prop_assert_eq!(
                err,
                RevocationError::InvertedInterval {
                    from,
                    until: until.unwrap(),
                }
            );
            prop_assert!(reg.revocations().is_empty());
        }
    }

    #[test]
    fn admission_and_relay_decisions_match_and_block_active_revocations(
        key_a in any::<[u8; 32]>(),
        key_b in any::<[u8; 32]>(),
        from in 10u64..5_000,
        span in 1u64..1_000,
        probe in 0u64..7_000,
        policy_version in any::<u64>(),
        payload in prop::collection::vec(any::<u8>(), 1..=64),
    ) {
        prop_assume!(key_a != key_b);
        let until = from + span;
        let mut reg = RevocationRegistry::new();

        reg.apply_revocation(RevocationRecord {
            record_id: "rev-key".to_string(),
            subject: RevocationSubject::Key(key_a),
            effective_from: from,
            effective_until: Some(until),
            reason: RevocationReason::KeyCompromise,
            recorded_at: from,
        })
        .unwrap();

        // Duplicate revocation ID is rejected.
        prop_assert_eq!(
            reg.apply_revocation(RevocationRecord {
                record_id: "rev-key".to_string(),
                subject: RevocationSubject::Key(key_b),
                effective_from: from,
                effective_until: None,
                reason: RevocationReason::KeyCompromise,
                recorded_at: from,
            }),
            Err(RevocationError::DuplicateRevocationId("rev-key".to_string()))
        );

        let decision = reg.admission_decision(&key_a, "peer-1", probe);
        prop_assert_eq!(decision, reg.relay_decision(&key_a, "peer-1", probe));

        let blocked = probe >= from && probe < until;
        prop_assert_eq!(reg.is_key_blocked_at(&key_a, probe), blocked);
        if blocked {
            prop_assert_eq!(decision, Decision::Deny(DenyReason::RevokedKey));
            prop_assert_eq!(
                reg.admit(
                    "rec-1".to_string(),
                    key_a,
                    "peer-1".to_string(),
                    probe,
                    policy_version,
                    None,
                    payload,
                ),
                Err(RevocationError::RevokedKey)
            );
            prop_assert!(reg.records().is_empty());
        } else {
            prop_assert_eq!(decision, Decision::Allow);
            prop_assert_eq!(
                reg.admit(
                    "rec-1".to_string(),
                    key_a,
                    "peer-1".to_string(),
                    probe,
                    policy_version,
                    Some(probe),
                    payload.clone(),
                ),
                Ok(())
            );
            let stored = reg.find_record("rec-1").unwrap();
            prop_assert_eq!(stored.admission_evidence.revocations_seen, 1);
            prop_assert_eq!(stored.admission_evidence.policy_version, policy_version);
            prop_assert_eq!(&stored.signed_bytes, &payload);
            prop_assert_eq!(stored.status.clone(), RecordStatus::Accepted);
        }
    }

    #[test]
    fn sweep_flags_quarantines_escalates_and_preserves_bytes_and_revalidation(
        seed_subj in any::<[u8; 32]>(),
        seed_other in any::<[u8; 32]>(),
        seed_attest in any::<[u8; 32]>(),
        t_early in 10u64..1_000,
        gap1 in 1u64..500,
        gap2 in 1u64..500,
        payload in prop::collection::vec(any::<u8>(), 1..=64),
    ) {
        let (sk_subj, vk_subj) = keypair(seed_subj);
        let (_, vk_other) = keypair(seed_other);
        let (sk_attest, vk_attest) = keypair(seed_attest);
        prop_assume!(vk_subj != vk_other && vk_subj != vk_attest);

        let t_mid = t_early + gap1;
        let t_late = t_mid + gap2;

        let mut reg = RevocationRegistry::new();
        reg.admit("r-early".to_string(), vk_subj, "p1".to_string(), t_early, 1, None, payload.clone()).unwrap();
        reg.admit("r-late".to_string(), vk_subj, "p1".to_string(), t_late, 2, None, payload.clone()).unwrap();
        reg.admit("r-other".to_string(), vk_other, "p2".to_string(), t_late, 3, None, payload.clone()).unwrap();

        // First revocation effective from t_mid: r-early -> Flagged, r-late -> Quarantined, r-other -> Accepted.
        let affected = reg
            .apply_revocation(RevocationRecord {
                record_id: "rev-1".to_string(),
                subject: RevocationSubject::Key(vk_subj),
                effective_from: t_mid,
                effective_until: None,
                reason: RevocationReason::KeyCompromise,
                recorded_at: t_late + 10,
            })
            .unwrap();
        prop_assert_eq!(affected, vec!["r-early".to_string(), "r-late".to_string()]);

        let early = reg.find_record("r-early").unwrap();
        prop_assert!(matches!(
            early.status,
            RecordStatus::Flagged { cause: AffectCause::AdmittedBeforeRevocation, .. }
        ), "expected AdmittedBeforeRevocation");
        prop_assert!(early.status.is_releasable());
        prop_assert_eq!(early.status.historical_validity(), HistoricalValidity::Indeterminate);
        prop_assert_eq!(&early.signed_bytes, &payload);

        let late = reg.find_record("r-late").unwrap();
        prop_assert!(matches!(
            late.status,
            RecordStatus::Quarantined { cause: AffectCause::AdmittedUnderRevocation, .. }
        ), "expected AdmittedUnderRevocation");
        prop_assert!(!late.status.is_releasable());
        prop_assert_eq!(late.status.historical_validity(), HistoricalValidity::Indeterminate);

        prop_assert_eq!(reg.find_record("r-other").unwrap().status.clone(), RecordStatus::Accepted);

        // Second revocation starting at t_early escalates r-early from Flagged -> Quarantined.
        let affected2 = reg
            .apply_revocation(RevocationRecord {
                record_id: "rev-2".to_string(),
                subject: RevocationSubject::Key(vk_subj),
                effective_from: t_early,
                effective_until: None,
                reason: RevocationReason::KeyCompromise,
                recorded_at: t_late + 20,
            })
            .unwrap();
        prop_assert_eq!(affected2, vec!["r-early".to_string()]);
        prop_assert!(!reg.find_record("r-early").unwrap().status.is_releasable());

        // Insufficient witness fails; sufficient witness clears r-early.
        prop_assert_eq!(
            reg.revalidate(
                "r-early",
                &RevalidationEvidence::WitnessedGoodThrough { through: t_early - 1 },
                t_late + 30,
            ),
            Err(RevocationError::InsufficientWitness {
                through: t_early - 1,
                admitted_at: t_early,
            })
        );
        prop_assert_eq!(
            reg.revalidate(
                "r-early",
                &RevalidationEvidence::WitnessedGoodThrough { through: t_early },
                t_late + 30,
            ),
            Ok(RevalidationMethod::IndependentWitness)
        );
        prop_assert!(reg.find_record("r-early").unwrap().status.is_releasable());
        prop_assert_eq!(
            reg.find_record("r-early").unwrap().status.historical_validity(),
            HistoricalValidity::Valid
        );

        // Re-attestation under revoked key fails with AttestingKeyRevoked.
        // Production revalidate (b02:582) verifies the signature under the
        // attesting key BEFORE the revocation check, so the signature must
        // be made by the revoked subject key itself to reach that check.
        let sig_attest = sk_subj.sign(&payload).to_bytes();
        prop_assert_eq!(
            reg.revalidate(
                "r-late",
                &RevalidationEvidence::Reattested {
                    key: vk_subj,
                    signature: sig_attest,
                },
                t_late + 40,
            ),
            Err(RevocationError::AttestingKeyRevoked)
        );

        // Re-attestation under unrevoked key with valid signature clears r-late, preserving signed_bytes.
        let sig_attest_good = sk_attest.sign(&payload).to_bytes();
        prop_assert_eq!(
            reg.revalidate(
                "r-late",
                &RevalidationEvidence::Reattested {
                    key: vk_attest,
                    signature: sig_attest_good,
                },
                t_late + 40,
            ),
            Ok(RevalidationMethod::Reattestation)
        );
        let late_after = reg.find_record("r-late").unwrap();
        prop_assert!(late_after.status.is_releasable());
        prop_assert_eq!(&late_after.signed_bytes, &payload);
        prop_assert_eq!(
            reg.revalidate(
                "r-late",
                &RevalidationEvidence::WitnessedGoodThrough { through: t_late },
                t_late + 50,
            ),
            Err(RevocationError::NotEligibleForRevalidation("r-late".to_string()))
        );
    }
}
