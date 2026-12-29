#![allow(clippy::unwrap_used, clippy::expect_used)]

//! Property-based tests for `id_sync::federation::slices::b02_key_revocation` (Run 112).
//!
//! Covers `RevocationRecord::interval_valid` and `covers` half-open boundaries,
//! `admission_decision`/`relay_decision` parity and `RevokedKey` precedence,
//! sweep classification (`Accepted` -> `Flagged`/`Quarantined`), escalation without
//! de-escalation, immutability of `signed_bytes` and `admission_evidence`,
//! `summary_at` conservation invariants, and `revalidate` via both independent
//! witnesses and strict Ed25519 re-attestation.

use ed25519_dalek::{Signer as _, SigningKey};
use id_sync::federation::slices::b02_key_revocation::{
    Decision, DenyReason, HistoricalValidity, RecordStatus, RevalidationEvidence,
    RevalidationMethod, RevocationError, RevocationReason, RevocationRecord, RevocationRegistry,
    RevocationSubject,
};
use proptest::prelude::*;

fn arb_bytes32() -> impl Strategy<Value = [u8; 32]> {
    prop::array::uniform32(any::<u8>())
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn revocation_interval_validity_and_covers_match_half_open_semantics(
        from in 0u64..10_000,
        until in prop::option::of(0u64..10_000),
        at in 0u64..10_000,
        key in arb_bytes32(),
    ) {
        let rec = RevocationRecord {
            record_id: "rev-interval".to_owned(),
            subject: RevocationSubject::Key(key),
            effective_from: from,
            effective_until: until,
            reason: RevocationReason::KeyCompromise,
            recorded_at: from,
        };

        let expected_valid = until.is_none_or(|u| from < u);
        prop_assert_eq!(rec.interval_valid(), expected_valid);

        let expected_covers = at >= from && until.is_none_or(|u| at < u);
        prop_assert_eq!(rec.covers(at), expected_covers);

        let mut reg = RevocationRegistry::new();
        let res = reg.apply_revocation(rec.clone());
        if expected_valid {
            prop_assert!(res.is_ok());
            // Duplicate revocation ID fails closed.
            prop_assert_eq!(
                reg.apply_revocation(rec),
                Err(RevocationError::DuplicateRevocationId("rev-interval".to_owned()))
            );
        } else {
            prop_assert_eq!(
                res,
                Err(RevocationError::InvertedInterval {
                    from,
                    until: until.unwrap_or(from),
                })
            );
            prop_assert!(reg.revocations().is_empty());
        }
    }

    #[test]
    fn sweep_escalation_stickiness_immutability_and_summary_conservation(
        key_a in arb_bytes32(),
        mut key_b in arb_bytes32(),
        admit_times in prop::collection::vec((0u64..200, any::<bool>(), any::<Option<u64>>()), 1..12),
        from1 in 60u64..160,
        bounded_width in prop::option::of(1u64..80),
        earlier_shift in 1u64..50,
    ) {
        if key_b == key_a {
            key_b[0] ^= 1;
        }
        let until1 = bounded_width.map(|w| from1 + w);
        let from2 = from1.saturating_sub(earlier_shift);

        let mut reg = RevocationRegistry::new();
        let mut expected_bytes = Vec::new();
        for (idx, (admitted_at, is_key_a, claimed_at)) in admit_times.iter().enumerate() {
            let id = format!("rec-{idx}");
            let key = if *is_key_a { key_a } else { key_b };
            let peer = if *is_key_a { "peer-a" } else { "peer-b" };
            let bytes = format!("signed-bytes-{idx}").into_bytes();
            reg.admit(
                id.clone(),
                key,
                peer.to_owned(),
                *admitted_at,
                7,
                *claimed_at,
                bytes.clone(),
            )
            .unwrap();
            expected_bytes.push((id, bytes, *admitted_at, *is_key_a));
        }

        // Duplicate record_id is rejected without mutating state.
        prop_assert_eq!(
            reg.admit("rec-0".to_owned(), key_a, "peer-a".to_owned(), 1, 7, None, vec![]),
            Err(RevocationError::DuplicateRecordId("rec-0".to_owned()))
        );

        let rev1 = RevocationRecord {
            record_id: "rev-1".to_owned(),
            subject: RevocationSubject::Key(key_a),
            effective_from: from1,
            effective_until: until1,
            reason: RevocationReason::KeyCompromise,
            recorded_at: 300,
        };
        let _ = reg.apply_revocation(rev1).unwrap();

        // Admission and relay decisions agree; RevokedKey takes precedence over DisabledPeer.
        prop_assert_eq!(
            reg.admission_decision(&key_a, "peer-a", from1),
            Decision::Deny(DenyReason::RevokedKey)
        );
        prop_assert_eq!(
            reg.relay_decision(&key_a, "peer-a", from1),
            reg.admission_decision(&key_a, "peer-a", from1)
        );
        prop_assert_eq!(reg.admission_decision(&key_b, "peer-b", from1), Decision::Allow);

        // Verify post-sweep status for every record.
        for (id, bytes, admitted_at, is_key_a) in &expected_bytes {
            let rec = reg.find_record(id).unwrap();
            prop_assert_eq!(&rec.signed_bytes, bytes);
            prop_assert_eq!(rec.admission_evidence.policy_version, 7);
            if !*is_key_a || until1.is_some_and(|u| *admitted_at >= u) {
                prop_assert_eq!(&rec.status, &RecordStatus::Accepted);
                prop_assert_eq!(rec.status.historical_validity(), HistoricalValidity::Valid);
            } else if *admitted_at >= from1 {
                prop_assert!(matches!(rec.status, RecordStatus::Quarantined { .. }), "expected RecordStatus::Quarantined");
                prop_assert!(!rec.status.is_releasable());
                prop_assert_eq!(rec.status.historical_validity(), HistoricalValidity::Indeterminate);
            } else {
                prop_assert!(matches!(rec.status, RecordStatus::Flagged { .. }), "expected RecordStatus::Flagged");
                prop_assert!(rec.status.is_releasable());
                prop_assert_eq!(rec.status.historical_validity(), HistoricalValidity::Indeterminate);
            }
        }

        // Apply a second indefinite peer revocation with earlier effective_from: flagged records >= from2 escalate to Quarantined.
        let rev2 = RevocationRecord {
            record_id: "rev-2".to_owned(),
            subject: RevocationSubject::Peer("peer-a".to_owned()),
            effective_from: from2,
            effective_until: None,
            reason: RevocationReason::PeerCompromise,
            recorded_at: 310,
        };
        let _ = reg.apply_revocation(rev2).unwrap();

        // When both key and peer are blocked at from1, RevokedKey is reported first; for key_b via peer-a, DisabledPeer.
        prop_assert_eq!(
            reg.admission_decision(&key_a, "peer-a", from1),
            Decision::Deny(DenyReason::RevokedKey)
        );
        prop_assert_eq!(
            reg.admission_decision(&key_b, "peer-a", from1),
            Decision::Deny(DenyReason::DisabledPeer)
        );

        for (id, _, admitted_at, is_key_a) in &expected_bytes {
            let rec = reg.find_record(id).unwrap();
            if *is_key_a && *admitted_at >= from2 {
                prop_assert!(matches!(rec.status, RecordStatus::Quarantined { .. }), "expected RecordStatus::Quarantined");
            }
        }

        // Summary conservation invariants hold at any query instant.
        let summary = reg.summary_at(from1);
        prop_assert_eq!(summary.total_revocations, 2);
        prop_assert_eq!(summary.total_records, expected_bytes.len());
        prop_assert_eq!(
            summary.accepted_records
                + summary.flagged_records
                + summary.quarantined_records
                + summary.revalidated_records,
            summary.total_records
        );
        prop_assert_eq!(summary.quarantined_records, reg.quarantined_count());
        prop_assert_eq!(
            summary.accepted_records + summary.flagged_records + summary.revalidated_records,
            reg.releasable_count()
        );
    }

    #[test]
    fn revalidation_enforces_eligibility_witness_coverage_and_strict_ed25519_attestation(
        subject_seed in arb_bytes32(),
        mut attest_seed in arb_bytes32(),
        admitted_at in 10u64..1_000,
        payload in prop::collection::vec(any::<u8>(), 1..64),
        sig_idx in 0usize..64,
        flip_mask in 1u8..=u8::MAX,
    ) {
        if attest_seed == subject_seed {
            attest_seed[0] ^= 1;
        }
        let subject_sk = SigningKey::from_bytes(&subject_seed);
        let subject_pk = subject_sk.verifying_key().to_bytes();
        let attest_sk = SigningKey::from_bytes(&attest_seed);
        let attest_pk = attest_sk.verifying_key().to_bytes();

        let mut reg = RevocationRegistry::new();
        reg.admit(
            "rec-w".to_owned(),
            subject_pk,
            "peer-1".to_owned(),
            admitted_at,
            1,
            None,
            payload.clone(),
        )
        .unwrap();
        reg.admit(
            "rec-a".to_owned(),
            subject_pk,
            "peer-1".to_owned(),
            admitted_at,
            1,
            None,
            payload.clone(),
        )
        .unwrap();

        // Accepted record is not eligible for revalidation; unknown record fails with UnknownRecord.
        prop_assert_eq!(
            reg.revalidate(
                "rec-w",
                &RevalidationEvidence::WitnessedGoodThrough {
                    through: admitted_at,
                },
                admitted_at + 5,
            ),
            Err(RevocationError::NotEligibleForRevalidation("rec-w".to_owned()))
        );
        prop_assert_eq!(
            reg.revalidate(
                "missing",
                &RevalidationEvidence::WitnessedGoodThrough {
                    through: admitted_at,
                },
                admitted_at + 5,
            ),
            Err(RevocationError::UnknownRecord("missing".to_owned()))
        );

        let rev = RevocationRecord {
            record_id: "rev-sub".to_owned(),
            subject: RevocationSubject::Key(subject_pk),
            effective_from: admitted_at,
            effective_until: None,
            reason: RevocationReason::KeyCompromise,
            recorded_at: admitted_at + 1,
        };
        let _ = reg.apply_revocation(rev).unwrap();

        // Insufficient witness fails; exact/later witness clears.
        prop_assert_eq!(
            reg.revalidate(
                "rec-w",
                &RevalidationEvidence::WitnessedGoodThrough {
                    through: admitted_at - 1,
                },
                admitted_at + 5,
            ),
            Err(RevocationError::InsufficientWitness {
                through: admitted_at - 1,
                admitted_at,
            })
        );
        prop_assert_eq!(
            reg.revalidate(
                "rec-w",
                &RevalidationEvidence::WitnessedGoodThrough {
                    through: admitted_at,
                },
                admitted_at + 5,
            ),
            Ok(RevalidationMethod::IndependentWitness)
        );
        // Already revalidated record cannot be revalidated again.
        prop_assert_eq!(
            reg.revalidate(
                "rec-w",
                &RevalidationEvidence::WitnessedGoodThrough {
                    through: admitted_at,
                },
                admitted_at + 6,
            ),
            Err(RevocationError::NotEligibleForRevalidation("rec-w".to_owned()))
        );

        // Revoked key cannot attest even with a valid signature.
        let revoked_sig = subject_sk.sign(&payload).to_bytes();
        prop_assert_eq!(
            reg.revalidate(
                "rec-a",
                &RevalidationEvidence::Reattested {
                    key: subject_pk,
                    signature: revoked_sig,
                },
                admitted_at + 5,
            ),
            Err(RevocationError::AttestingKeyRevoked)
        );

        // Corrupted signature under unrevoked key fails with BadAttestationSignature.
        let valid_sig = attest_sk.sign(&payload).to_bytes();
        let mut bad_sig = valid_sig;
        bad_sig[sig_idx] ^= flip_mask;
        prop_assert_eq!(
            reg.revalidate(
                "rec-a",
                &RevalidationEvidence::Reattested {
                    key: attest_pk,
                    signature: bad_sig,
                },
                admitted_at + 5,
            ),
            Err(RevocationError::BadAttestationSignature)
        );

        // Valid signature under unrevoked key clears rec-a.
        if attest_pk != subject_pk {
            prop_assert_eq!(
                reg.revalidate(
                    "rec-a",
                    &RevalidationEvidence::Reattested {
                        key: attest_pk,
                        signature: valid_sig,
                    },
                    admitted_at + 5,
                ),
                Ok(RevalidationMethod::Reattestation)
            );
            prop_assert_eq!(
                reg.find_record("rec-a").unwrap().status.historical_validity(),
                HistoricalValidity::Valid
            );
        }
    }
}
