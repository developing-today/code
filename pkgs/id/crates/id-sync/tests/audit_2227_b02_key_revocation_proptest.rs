//! Property-based and boundary tests for `federation::slices::b02_key_revocation`.
//!
//! Verifies revocation interval semantics, admission/relay parity and key
//! precedence, one-way quarantine escalation without mutating stored bytes,
//! witness and Ed25519 re-attestation revalidation rules, and telemetry
//! summary invariants.

use ed25519_dalek::{Signer, SigningKey};
use id_sync::federation::slices::b02_key_revocation::{
    AffectCause, Decision, DenyReason, HistoricalValidity, RecordStatus, RevalidationEvidence,
    RevalidationMethod, RevocationError, RevocationReason, RevocationRecord, RevocationRegistry,
    RevocationSubject,
};
use proptest::prelude::*;

fn reason_strategy() -> impl Strategy<Value = RevocationReason> {
    prop::sample::select(vec![
        RevocationReason::KeyCompromise,
        RevocationReason::PeerCompromise,
        RevocationReason::AdministrativeDisable,
    ])
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    #[test]
    fn revocation_record_interval_and_covers_boundaries(
        from in 0u64..1_000_000u64,
        span in 1u64..100_000u64,
        at in 0u64..1_200_000u64,
        reason in reason_strategy(),
    ) {
        let until = from.saturating_add(span);
        let bounded = RevocationRecord {
            record_id: "rev-bounded".to_owned(),
            subject: RevocationSubject::Peer("peer-1".to_owned()),
            effective_from: from,
            effective_until: Some(until),
            reason,
            recorded_at: from,
        };
        prop_assert!(bounded.interval_valid());
        prop_assert_eq!(bounded.covers(at), at >= from && at < until);
        prop_assert!(bounded.covers(from));
        prop_assert!(!bounded.covers(until));

        let unbounded = RevocationRecord {
            record_id: "rev-unbounded".to_owned(),
            subject: RevocationSubject::Peer("peer-1".to_owned()),
            effective_from: from,
            effective_until: None,
            reason,
            recorded_at: from,
        };
        prop_assert!(unbounded.interval_valid());
        prop_assert_eq!(unbounded.covers(at), at >= from);
    }

    #[test]
    fn key_and_peer_revocation_blocks_admission_and_relay_with_key_precedence(
        key in any::<[u8; 32]>(),
        from in 100u64..500_000u64,
        span in 10u64..10_000u64,
        reason in reason_strategy(),
    ) {
        let until = from.saturating_add(span);
        let mut reg = RevocationRegistry::new();

        prop_assert_eq!(reg.admission_decision(&key, "peer-a", from), Decision::Allow);
        prop_assert_eq!(reg.relay_decision(&key, "peer-a", from), Decision::Allow);

        let peer_rev = RevocationRecord {
            record_id: "rev-peer".to_owned(),
            subject: RevocationSubject::Peer("peer-a".to_owned()),
            effective_from: from,
            effective_until: Some(until),
            reason,
            recorded_at: from,
        };
        prop_assert!(reg.apply_revocation(peer_rev).is_ok());
        prop_assert_eq!(
            reg.admission_decision(&key, "peer-a", from),
            Decision::Deny(DenyReason::DisabledPeer)
        );
        prop_assert_eq!(
            reg.relay_decision(&key, "peer-a", from),
            reg.admission_decision(&key, "peer-a", from)
        );
        prop_assert_eq!(
            reg.admit("rec-1".to_owned(), key, "peer-a".to_owned(), from, 1, None, vec![1, 2, 3]),
            Err(RevocationError::DisabledPeer)
        );

        let key_rev = RevocationRecord {
            record_id: "rev-key".to_owned(),
            subject: RevocationSubject::Key(key),
            effective_from: from,
            effective_until: None,
            reason,
            recorded_at: from,
        };
        prop_assert!(reg.apply_revocation(key_rev).is_ok());
        prop_assert_eq!(
            reg.admission_decision(&key, "peer-a", from),
            Decision::Deny(DenyReason::RevokedKey)
        );
        prop_assert_eq!(
            reg.relay_decision(&key, "peer-a", from),
            Decision::Deny(DenyReason::RevokedKey)
        );
        prop_assert_eq!(
            reg.admit("rec-2".to_owned(), key, "peer-a".to_owned(), from, 1, None, vec![4, 5]),
            Err(RevocationError::RevokedKey)
        );
        prop_assert!(reg.records().is_empty());
    }

    #[test]
    fn retroactive_revocation_flags_prior_quarantines_during_and_escalates(
        key in any::<[u8; 32]>(),
        other_key in any::<[u8; 32]>(),
        t_early in 100u64..10_000u64,
        gap in 10u64..5_000u64,
        payload in prop::collection::vec(any::<u8>(), 1..64),
    ) {
        prop_assume!(key != other_key);
        let t_mid = t_early.saturating_add(gap);
        let t_late = t_mid.saturating_add(gap);
        let mut reg = RevocationRegistry::new();

        prop_assert!(reg.admit("r-early".to_owned(), key, "p1".to_owned(), t_early, 7, Some(1), payload.clone()).is_ok());
        prop_assert!(reg.admit("r-late".to_owned(), key, "p1".to_owned(), t_late, 7, Some(2), payload.clone()).is_ok());
        prop_assert!(reg.admit("r-other".to_owned(), other_key, "p2".to_owned(), t_late, 7, None, payload.clone()).is_ok());

        let rev1 = RevocationRecord {
            record_id: "rev-mid".to_owned(),
            subject: RevocationSubject::Key(key),
            effective_from: t_mid,
            effective_until: None,
            reason: RevocationReason::KeyCompromise,
            recorded_at: t_late.saturating_add(1),
        };
        let affected1 = reg.apply_revocation(rev1);
        prop_assert_eq!(affected1, Ok(vec!["r-early".to_owned(), "r-late".to_owned()]));

        if let Some(early) = reg.find_record("r-early") {
            prop_assert!(matches!(
                early.status,
                RecordStatus::Flagged {
                    cause: AffectCause::AdmittedBeforeRevocation,
                    ..
                }
            ), "expected Flagged for the early record");
            prop_assert!(early.status.is_releasable());
            prop_assert_eq!(early.status.historical_validity(), HistoricalValidity::Indeterminate);
            prop_assert_eq!(&early.signed_bytes, &payload);
        } else {
            prop_assert!(false);
        }

        if let Some(late) = reg.find_record("r-late") {
            prop_assert!(matches!(
                late.status,
                RecordStatus::Quarantined {
                    cause: AffectCause::AdmittedUnderRevocation,
                    ..
                }
            ), "expected Quarantined for the late record");
            prop_assert!(!late.status.is_releasable());
            prop_assert_eq!(late.status.historical_validity(), HistoricalValidity::Indeterminate);
            prop_assert_eq!(&late.signed_bytes, &payload);
        } else {
            prop_assert!(false);
        }

        if let Some(other) = reg.find_record("r-other") {
            prop_assert_eq!(&other.status, &RecordStatus::Accepted);
            prop_assert_eq!(other.status.historical_validity(), HistoricalValidity::Valid);
        } else {
            prop_assert!(false);
        }

        let summary = reg.summary_at(t_late);
        prop_assert_eq!(summary.total_records, 3);
        prop_assert_eq!(summary.accepted_records, 1);
        prop_assert_eq!(summary.flagged_records, 1);
        prop_assert_eq!(summary.quarantined_records, 1);
        prop_assert_eq!(summary.revalidated_records, 0);
        prop_assert_eq!(reg.quarantined_count(), 1);
        prop_assert_eq!(reg.releasable_count(), 2);

        let rev2 = RevocationRecord {
            record_id: "rev-earlier".to_owned(),
            subject: RevocationSubject::Key(key),
            effective_from: t_early,
            effective_until: None,
            reason: RevocationReason::KeyCompromise,
            recorded_at: t_late.saturating_add(2),
        };
        let affected2 = reg.apply_revocation(rev2);
        prop_assert_eq!(affected2, Ok(vec!["r-early".to_owned()]));
        prop_assert_eq!(reg.quarantined_count(), 2);
        prop_assert_eq!(reg.releasable_count(), 1);
    }

    #[test]
    fn revalidation_witness_and_reattestation_invariants(
        bad_seed in any::<[u8; 32]>(),
        good_seed in any::<[u8; 32]>(),
        admitted_at in 10u64..100_000u64,
        payload in prop::collection::vec(any::<u8>(), 1..64),
    ) {
        prop_assume!(bad_seed != good_seed);
        let bad_sk = SigningKey::from_bytes(&bad_seed);
        let good_sk = SigningKey::from_bytes(&good_seed);
        let bad_vk = bad_sk.verifying_key().to_bytes();
        let good_vk = good_sk.verifying_key().to_bytes();

        let mut reg = RevocationRegistry::new();
        prop_assert!(reg.admit("r1".to_owned(), bad_vk, "p1".to_owned(), admitted_at, 1, None, payload.clone()).is_ok());
        prop_assert!(reg.admit("r2".to_owned(), bad_vk, "p1".to_owned(), admitted_at, 1, None, payload.clone()).is_ok());

        let rev = RevocationRecord {
            record_id: "rev-bad".to_owned(),
            subject: RevocationSubject::Key(bad_vk),
            effective_from: admitted_at,
            effective_until: None,
            reason: RevocationReason::KeyCompromise,
            recorded_at: admitted_at.saturating_add(5),
        };
        prop_assert!(reg.apply_revocation(rev).is_ok());

        let too_early = admitted_at.saturating_sub(1);
        prop_assert_eq!(
            reg.revalidate("r1", &RevalidationEvidence::WitnessedGoodThrough { through: too_early }, admitted_at.saturating_add(10)),
            Err(RevocationError::InsufficientWitness { through: too_early, admitted_at })
        );
        prop_assert_eq!(
            reg.revalidate("r1", &RevalidationEvidence::WitnessedGoodThrough { through: admitted_at }, admitted_at.saturating_add(10)),
            Ok(RevalidationMethod::IndependentWitness)
        );
        prop_assert_eq!(
            reg.revalidate("r1", &RevalidationEvidence::WitnessedGoodThrough { through: admitted_at }, admitted_at.saturating_add(11)),
            Err(RevocationError::NotEligibleForRevalidation("r1".to_owned()))
        );

        let bad_sig = bad_sk.sign(&payload).to_bytes();
        prop_assert_eq!(
            reg.revalidate(
                "r2",
                &RevalidationEvidence::Reattested { key: bad_vk, signature: bad_sig },
                admitted_at.saturating_add(10),
            ),
            Err(RevocationError::AttestingKeyRevoked)
        );

        let mut forged_sig = good_sk.sign(&payload).to_bytes();
        forged_sig[0] ^= 0xFF;
        prop_assert_eq!(
            reg.revalidate(
                "r2",
                &RevalidationEvidence::Reattested { key: good_vk, signature: forged_sig },
                admitted_at.saturating_add(10),
            ),
            Err(RevocationError::BadAttestationSignature)
        );

        let valid_sig = good_sk.sign(&payload).to_bytes();
        prop_assert_eq!(
            reg.revalidate(
                "r2",
                &RevalidationEvidence::Reattested { key: good_vk, signature: valid_sig },
                admitted_at.saturating_add(10),
            ),
            Ok(RevalidationMethod::Reattestation)
        );
        prop_assert_eq!(reg.quarantined_count(), 0);
        prop_assert_eq!(reg.releasable_count(), 2);
    }
}

#[test]
fn duplicate_ids_inverted_interval_and_error_display() {
    let mut reg = RevocationRegistry::new();
    let key = [7u8; 32];

    let inverted = RevocationRecord {
        record_id: "rev-inv".to_owned(),
        subject: RevocationSubject::Key(key),
        effective_from: 50,
        effective_until: Some(50),
        reason: RevocationReason::AdministrativeDisable,
        recorded_at: 50,
    };
    assert!(!inverted.interval_valid());
    assert_eq!(
        reg.apply_revocation(inverted),
        Err(RevocationError::InvertedInterval {
            from: 50,
            until: 50
        })
    );

    let ok_rev = RevocationRecord {
        record_id: "rev-ok".to_owned(),
        subject: RevocationSubject::Peer("peer-x".to_owned()),
        effective_from: 100,
        effective_until: Some(200),
        reason: RevocationReason::PeerCompromise,
        recorded_at: 100,
    };
    assert!(reg.apply_revocation(ok_rev.clone()).is_ok());
    assert_eq!(
        reg.apply_revocation(ok_rev),
        Err(RevocationError::DuplicateRevocationId("rev-ok".to_owned()))
    );

    assert!(
        reg.admit(
            "rec-a".to_owned(),
            key,
            "peer-y".to_owned(),
            10,
            1,
            None,
            vec![9]
        )
        .is_ok()
    );
    assert_eq!(
        reg.admit(
            "rec-a".to_owned(),
            key,
            "peer-y".to_owned(),
            11,
            1,
            None,
            vec![9]
        ),
        Err(RevocationError::DuplicateRecordId("rec-a".to_owned()))
    );
    assert_eq!(
        reg.revalidate(
            "missing",
            &RevalidationEvidence::WitnessedGoodThrough { through: 10 },
            20
        ),
        Err(RevocationError::UnknownRecord("missing".to_owned()))
    );
    assert_eq!(
        reg.revalidate(
            "rec-a",
            &RevalidationEvidence::WitnessedGoodThrough { through: 10 },
            20
        ),
        Err(RevocationError::NotEligibleForRevalidation(
            "rec-a".to_owned()
        ))
    );

    let reasons = [
        RevocationReason::KeyCompromise,
        RevocationReason::PeerCompromise,
        RevocationReason::AdministrativeDisable,
    ];
    for r in reasons {
        assert!(!r.to_string().is_empty());
    }
    let errs = [
        RevocationError::DuplicateRevocationId("x".to_owned()),
        RevocationError::DuplicateRecordId("x".to_owned()),
        RevocationError::InvertedInterval { from: 2, until: 1 },
        RevocationError::RevokedKey,
        RevocationError::DisabledPeer,
        RevocationError::UnknownRecord("x".to_owned()),
        RevocationError::NotEligibleForRevalidation("x".to_owned()),
        RevocationError::InsufficientWitness {
            through: 1,
            admitted_at: 2,
        },
        RevocationError::AttestingKeyRevoked,
        RevocationError::BadAttestationSignature,
    ];
    for e in errs {
        assert!(!e.to_string().is_empty());
    }
}
