#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! Property-based audit suite for `id_sync::federation::slices::b02_key_revocation`.
//!
//! Covers interval validity and half-open `[effective_from, effective_until)`
//! coverage, key-before-peer denial precedence on admission and relay,
//! retrospective sweep transitions (`Accepted -> Flagged -> Quarantined` without
//! mutating `signed_bytes` or `admission_evidence`), and explicit revalidation
//! via independent witness or fresh Ed25519 re-attestation.
//!
//! Refs #4406, #20785.

use ed25519_dalek::{Signer as _, SigningKey};
use id_sync::federation::slices::b02_key_revocation::{
    AffectCause, Decision, DenyReason, HistoricalValidity, RecordStatus, RevalidationEvidence,
    RevalidationMethod, RevocationError, RevocationReason, RevocationRecord, RevocationRegistry,
    RevocationSubject,
};
use proptest::prelude::*;

fn arb_reason() -> impl Strategy<Value = RevocationReason> {
    prop_oneof![
        Just(RevocationReason::KeyCompromise),
        Just(RevocationReason::PeerCompromise),
        Just(RevocationReason::AdministrativeDisable),
    ]
}

fn arb_time() -> impl Strategy<Value = u64> {
    prop_oneof![
        Just(0u64),
        Just(1u64),
        Just(u64::MAX - 1),
        Just(u64::MAX),
        any::<u64>(),
    ]
}

proptest! {
    #[test]
    fn prop_interval_validity_and_half_open_coverage(
        from in arb_time(),
        until in prop::option::of(arb_time()),
        at in arb_time(),
        reason in arb_reason(),
    ) {
        let rec = RevocationRecord {
            record_id: "rev-1".to_owned(),
            subject: RevocationSubject::Peer("peer-a".to_owned()),
            effective_from: from,
            effective_until: until,
            reason,
            recorded_at: from,
        };
        let expected_valid = until.is_none_or(|u| from < u);
        prop_assert_eq!(rec.interval_valid(), expected_valid);
        let expected_covers = at >= from && until.is_none_or(|u| at < u);
        prop_assert_eq!(rec.covers(at), expected_covers);
        prop_assert!(!reason.to_string().is_empty());

        let mut reg = RevocationRegistry::new();
        let res = reg.apply_revocation(rec);
        if expected_valid {
            prop_assert!(res.is_ok());
            prop_assert_eq!(reg.revocations().len(), 1);
            prop_assert_eq!(reg.active_revocations_at(at), usize::from(expected_covers));
            prop_assert_eq!(reg.is_peer_blocked_at("peer-a", at), expected_covers);
        } else {
            prop_assert!(matches!(res, Err(RevocationError::InvertedInterval { .. })), "expected InvertedInterval");
            prop_assert!(reg.revocations().is_empty());
        }
    }

    #[test]
    fn prop_admission_and_relay_decisions_match_with_key_precedence(
        key_a in any::<[u8; 32]>(),
        key_b in any::<[u8; 32]>(),
        from in 10u64..=10_000,
        span in 1u64..=1_000,
        probe in 0u64..=12_000,
    ) {
        prop_assume!(key_a != key_b);
        let until = from + span;
        let mut reg = RevocationRegistry::new();
        reg.apply_revocation(RevocationRecord {
            record_id: "rev-key".to_owned(),
            subject: RevocationSubject::Key(key_a),
            effective_from: from,
            effective_until: Some(until),
            reason: RevocationReason::KeyCompromise,
            recorded_at: from,
        })
        .unwrap();
        reg.apply_revocation(RevocationRecord {
            record_id: "rev-peer".to_owned(),
            subject: RevocationSubject::Peer("p1".to_owned()),
            effective_from: from,
            effective_until: Some(until),
            reason: RevocationReason::PeerCompromise,
            recorded_at: from,
        })
        .unwrap();

        let in_window = probe >= from && probe < until;
        // Both blocked -> RevokedKey precedes DisabledPeer.
        let both = reg.admission_decision(&key_a, "p1", probe);
        prop_assert_eq!(both, reg.relay_decision(&key_a, "p1", probe));
        if in_window {
            prop_assert_eq!(both, Decision::Deny(DenyReason::RevokedKey));
        } else {
            prop_assert_eq!(both, Decision::Allow);
        }

        // Only peer blocked -> DisabledPeer.
        let peer_only = reg.admission_decision(&key_b, "p1", probe);
        prop_assert_eq!(peer_only, reg.relay_decision(&key_b, "p1", probe));
        if in_window {
            prop_assert_eq!(peer_only, Decision::Deny(DenyReason::DisabledPeer));
        } else {
            prop_assert_eq!(peer_only, Decision::Allow);
        }

        // Neither blocked -> Allow.
        prop_assert_eq!(reg.admission_decision(&key_b, "p2", probe), Decision::Allow);
    }

    #[test]
    fn prop_sweep_flags_quarantines_escalates_and_preserves_signed_bytes(
        key_bytes in any::<[u8; 32]>(),
        signed_bytes in prop::collection::vec(any::<u8>(), 1..=64),
        t_early in 10u64..=500,
        t_mid in 501u64..=1_000,
        t_late in 1_001u64..=1_500,
    ) {
        let mut reg = RevocationRegistry::new();
        reg.admit(
            "rec-early".to_owned(),
            key_bytes,
            "peer-1".to_owned(),
            t_early,
            1,
            Some(999_999),
            signed_bytes.clone(),
        )
        .unwrap();
        reg.admit(
            "rec-mid".to_owned(),
            key_bytes,
            "peer-1".to_owned(),
            t_mid,
            2,
            None,
            signed_bytes.clone(),
        )
        .unwrap();
        reg.admit(
            "rec-late".to_owned(),
            key_bytes,
            "peer-1".to_owned(),
            t_late,
            3,
            None,
            signed_bytes.clone(),
        )
        .unwrap();

        // Duplicate record_id rejected.
        prop_assert_eq!(
            reg.admit(
                "rec-early".to_owned(),
                key_bytes,
                "peer-1".to_owned(),
                t_early,
                1,
                None,
                vec![1],
            ),
            Err(RevocationError::DuplicateRecordId("rec-early".to_owned()))
        );

        // First revocation starts at t_late: early & mid -> Flagged, late -> Quarantined.
        let affected_1 = reg
            .apply_revocation(RevocationRecord {
                record_id: "rev-1".to_owned(),
                subject: RevocationSubject::Key(key_bytes),
                effective_from: t_late,
                effective_until: None,
                reason: RevocationReason::KeyCompromise,
                recorded_at: t_late + 10,
            })
            .unwrap();
        prop_assert_eq!(affected_1, vec!["rec-early", "rec-mid", "rec-late"]);

        let early_rec = reg.find_record("rec-early").unwrap();
        prop_assert_eq!(&early_rec.signed_bytes, &signed_bytes);
        prop_assert!(early_rec.status.is_releasable());
        prop_assert_eq!(early_rec.status.historical_validity(), HistoricalValidity::Indeterminate);
        prop_assert!(matches!(
            early_rec.status,
            RecordStatus::Flagged { cause: AffectCause::AdmittedBeforeRevocation, .. }
        ), "expected Flagged for the early record");

        let late_rec = reg.find_record("rec-late").unwrap();
        prop_assert!(!late_rec.status.is_releasable());
        prop_assert_eq!(late_rec.status.historical_validity(), HistoricalValidity::Indeterminate);
        prop_assert!(matches!(
            late_rec.status,
            RecordStatus::Quarantined { cause: AffectCause::AdmittedUnderRevocation, .. }
        ), "expected Quarantined for the late record");

        // Second earlier revocation at t_mid escalates rec-mid from Flagged -> Quarantined.
        let affected_2 = reg
            .apply_revocation(RevocationRecord {
                record_id: "rev-2".to_owned(),
                subject: RevocationSubject::Key(key_bytes),
                effective_from: t_mid,
                effective_until: None,
                reason: RevocationReason::KeyCompromise,
                recorded_at: t_late + 20,
            })
            .unwrap();
        prop_assert_eq!(affected_2, vec!["rec-mid"]);
        prop_assert_eq!(reg.quarantined_count(), 2);
        prop_assert_eq!(reg.releasable_count(), 1);

        let summary = reg.summary_at(t_late + 20);
        prop_assert_eq!(summary.total_records, 3);
        prop_assert_eq!(summary.flagged_records, 1);
        prop_assert_eq!(summary.quarantined_records, 2);
        prop_assert_eq!(summary.accepted_records, 0);
        prop_assert_eq!(summary.revalidated_records, 0);
    }

    #[test]
    fn prop_revalidation_witness_and_reattestation_enforce_bounds_and_key_status(
        compromised_seed in any::<[u8; 32]>(),
        good_seed in any::<[u8; 32]>(),
        payload in prop::collection::vec(any::<u8>(), 1..=64),
        admitted_at in 100u64..=10_000,
    ) {
        prop_assume!(compromised_seed != good_seed);
        let bad_key = SigningKey::from_bytes(&compromised_seed);
        let bad_pub = bad_key.verifying_key().to_bytes();
        let good_key = SigningKey::from_bytes(&good_seed);
        let good_pub = good_key.verifying_key().to_bytes();

        let mut reg = RevocationRegistry::new();
        reg.admit(
            "r1".to_owned(),
            bad_pub,
            "p1".to_owned(),
            admitted_at,
            1,
            None,
            payload.clone(),
        )
        .unwrap();
        reg.admit(
            "r2".to_owned(),
            bad_pub,
            "p1".to_owned(),
            admitted_at,
            1,
            None,
            payload.clone(),
        )
        .unwrap();

        // Accepted record is not eligible for revalidation.
        prop_assert_eq!(
            reg.revalidate(
                "r1",
                &RevalidationEvidence::WitnessedGoodThrough { through: admitted_at },
                admitted_at + 1,
            ),
            Err(RevocationError::NotEligibleForRevalidation("r1".to_owned()))
        );

        reg.apply_revocation(RevocationRecord {
            record_id: "rev-bad".to_owned(),
            subject: RevocationSubject::Key(bad_pub),
            effective_from: admitted_at,
            effective_until: None,
            reason: RevocationReason::KeyCompromise,
            recorded_at: admitted_at + 1,
        })
        .unwrap();

        // Witness before admitted_at fails with InsufficientWitness.
        prop_assert_eq!(
            reg.revalidate(
                "r1",
                &RevalidationEvidence::WitnessedGoodThrough {
                    through: admitted_at - 1,
                },
                admitted_at + 2,
            ),
            Err(RevocationError::InsufficientWitness {
                through: admitted_at - 1,
                admitted_at,
            })
        );

        // Witness covering admitted_at succeeds and transitions to Revalidated.
        let m1 = reg
            .revalidate(
                "r1",
                &RevalidationEvidence::WitnessedGoodThrough {
                    through: admitted_at,
                },
                admitted_at + 2,
            )
            .unwrap();
        prop_assert_eq!(m1, RevalidationMethod::IndependentWitness);
        prop_assert!(reg.find_record("r1").unwrap().status.is_releasable());
        prop_assert_eq!(
            reg.find_record("r1").unwrap().status.historical_validity(),
            HistoricalValidity::Valid
        );

        // Re-attestation under the revoked key fails with AttestingKeyRevoked.
        let bad_sig = bad_key.sign(&payload).to_bytes();
        prop_assert_eq!(
            reg.revalidate(
                "r2",
                &RevalidationEvidence::Reattested {
                    key: bad_pub,
                    signature: bad_sig,
                },
                admitted_at + 2,
            ),
            Err(RevocationError::AttestingKeyRevoked)
        );

        // Re-attestation under an unrevoked key succeeds.
        let good_sig = good_key.sign(&payload).to_bytes();
        let m2 = reg
            .revalidate(
                "r2",
                &RevalidationEvidence::Reattested {
                    key: good_pub,
                    signature: good_sig,
                },
                admitted_at + 2,
            )
            .unwrap();
        prop_assert_eq!(m2, RevalidationMethod::Reattestation);
        prop_assert_eq!(reg.quarantined_count(), 0);
        prop_assert_eq!(reg.releasable_count(), 2);
    }
}
