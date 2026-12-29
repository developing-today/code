//! Property-based tests for `federation::slices::b02_key_revocation` (Refs #10204).
//!
//! Covers revocation interval validation and boundary coverage, admission and
//! relay decision parity, historical sweep flagging/quarantine/escalation with
//! immutable signed bytes, witness and Ed25519 re-attestation revalidation,
//! and observability summary partition invariants.

use ed25519_dalek::{Signer, SigningKey};
use id_sync::federation::slices::b02_key_revocation::{
    AffectCause, Decision, DenyReason, HistoricalValidity, RecordStatus, RevalidationEvidence,
    RevalidationMethod, RevocationError, RevocationReason, RevocationRecord, RevocationRegistry,
    RevocationSubject,
};
use proptest::prelude::*;

fn make_key_revocation(
    id: &str,
    key: [u8; 32],
    from: u64,
    until: Option<u64>,
    recorded_at: u64,
) -> RevocationRecord {
    RevocationRecord {
        record_id: id.to_owned(),
        subject: RevocationSubject::Key(key),
        effective_from: from,
        effective_until: until,
        reason: RevocationReason::KeyCompromise,
        recorded_at,
    }
}

fn make_peer_revocation(
    id: &str,
    peer: &str,
    from: u64,
    until: Option<u64>,
    recorded_at: u64,
) -> RevocationRecord {
    RevocationRecord {
        record_id: id.to_owned(),
        subject: RevocationSubject::Peer(peer.to_owned()),
        effective_from: from,
        effective_until: until,
        reason: RevocationReason::PeerCompromise,
        recorded_at,
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn interval_validation_and_covers_boundaries(
        key in any::<[u8; 32]>(),
        from in 1u64..10_000,
        span in 1u64..5_000,
        back in 0u64..=1_000,
        query in 0u64..20_000,
    ) {
        let mut reg = RevocationRegistry::new();

        // Inverted or empty bounded interval (until <= from) is rejected atomically.
        let bad_until = from.saturating_sub(back);
        let bad = make_key_revocation("rev-bad", key, from, Some(bad_until), from);
        prop_assert!(!bad.interval_valid());
        prop_assert_eq!(
            reg.apply_revocation(bad),
            Err(RevocationError::InvertedInterval {
                from,
                until: bad_until,
            })
        );
        prop_assert!(reg.revocations().is_empty());

        // Valid bounded interval [from, from + span).
        let until = from + span;
        let bounded = make_key_revocation("rev-ok", key, from, Some(until), from);
        prop_assert!(bounded.interval_valid());
        prop_assert_eq!(bounded.covers(query), query >= from && query < until);
        prop_assert!(bounded.covers(from));
        prop_assert!(!bounded.covers(from - 1));
        prop_assert!(!bounded.covers(until));

        prop_assert_eq!(reg.apply_revocation(bounded.clone()), Ok(Vec::new()));
        // Duplicate revocation id is rejected.
        prop_assert_eq!(
            reg.apply_revocation(bounded),
            Err(RevocationError::DuplicateRevocationId("rev-ok".to_owned()))
        );
        prop_assert_eq!(reg.revocations().len(), 1);

        // Unbounded interval covers all times >= from.
        let unbounded = make_key_revocation("rev-inf", key, from, None, from);
        prop_assert!(unbounded.interval_valid());
        prop_assert_eq!(unbounded.covers(query), query >= from);
        prop_assert!(unbounded.covers(u64::MAX));
    }

    #[test]
    fn admission_and_relay_decisions_match_and_block_active_subjects(
        key_a in any::<[u8; 32]>(),
        key_b in any::<[u8; 32]>(),
        from in 10u64..5_000,
        span in 5u64..1_000,
        query in 0u64..8_000,
        payload in prop::collection::vec(any::<u8>(), 0..64),
    ) {
        prop_assume!(key_a != key_b);
        let until = from + span;

        let mut reg = RevocationRegistry::new();
        prop_assert_eq!(
            reg.apply_revocation(make_key_revocation("rk", key_a, from, Some(until), from)),
            Ok(Vec::new())
        );
        prop_assert_eq!(
            reg.apply_revocation(make_peer_revocation("rp", "peer-x", from, Some(until), from)),
            Ok(Vec::new())
        );

        let in_window = query >= from && query < until;

        // Admission and relay decisions are always identical.
        prop_assert_eq!(
            reg.admission_decision(&key_a, "peer-x", query),
            reg.relay_decision(&key_a, "peer-x", query)
        );
        prop_assert_eq!(
            reg.admission_decision(&key_b, "peer-x", query),
            reg.relay_decision(&key_b, "peer-x", query)
        );
        prop_assert_eq!(
            reg.admission_decision(&key_b, "peer-y", query),
            reg.relay_decision(&key_b, "peer-y", query)
        );

        if in_window {
            // Key revocation takes precedence when both key and peer are blocked.
            prop_assert_eq!(
                reg.admission_decision(&key_a, "peer-x", query),
                Decision::Deny(DenyReason::RevokedKey)
            );
            prop_assert_eq!(
                reg.admission_decision(&key_b, "peer-x", query),
                Decision::Deny(DenyReason::DisabledPeer)
            );
            prop_assert_eq!(
                reg.admit("rec-k".to_owned(), key_a, "peer-y".to_owned(), query, 1, None, payload.clone()),
                Err(RevocationError::RevokedKey)
            );
            prop_assert_eq!(
                reg.admit("rec-p".to_owned(), key_b, "peer-x".to_owned(), query, 1, None, payload.clone()),
                Err(RevocationError::DisabledPeer)
            );
        } else {
            prop_assert_eq!(
                reg.admission_decision(&key_a, "peer-x", query),
                Decision::Allow
            );
            prop_assert_eq!(
                reg.admit("rec-ok".to_owned(), key_a, "peer-x".to_owned(), query, 7, Some(query), payload.clone()),
                Ok(())
            );
            // Duplicate record id is rejected without mutating stored records.
            prop_assert_eq!(
                reg.admit("rec-ok".to_owned(), key_b, "peer-y".to_owned(), query, 7, None, payload),
                Err(RevocationError::DuplicateRecordId("rec-ok".to_owned()))
            );
        }
    }

    #[test]
    fn sweep_flags_prior_quarantines_during_escalates_and_preserves_bytes(
        key_a in any::<[u8; 32]>(),
        key_b in any::<[u8; 32]>(),
        t_before in 10u64..1_000,
        d1 in 1u64..500,
        d2 in 1u64..500,
        d3 in 1u64..500,
        bytes_before in prop::collection::vec(any::<u8>(), 1..64),
        bytes_during in prop::collection::vec(any::<u8>(), 1..64),
    ) {
        prop_assume!(key_a != key_b);
        let from = t_before + d1;
        let t_during = from;
        let until = from + d2;
        let t_after = until + d3;

        let mut reg = RevocationRegistry::new();
        prop_assert_eq!(
            reg.admit("r-before".to_owned(), key_a, "p1".to_owned(), t_before, 1, Some(999_999), bytes_before.clone()),
            Ok(())
        );
        prop_assert_eq!(
            reg.admit("r-during".to_owned(), key_a, "p1".to_owned(), t_during, 2, Some(0), bytes_during.clone()),
            Ok(())
        );
        prop_assert_eq!(
            reg.admit("r-after".to_owned(), key_a, "p1".to_owned(), t_after, 3, None, b"after".to_vec()),
            Ok(())
        );
        prop_assert_eq!(
            reg.admit("r-other".to_owned(), key_b, "p2".to_owned(), t_during, 4, None, b"other".to_vec()),
            Ok(())
        );

        let affected = reg.apply_revocation(make_key_revocation(
            "rev-1",
            key_a,
            from,
            Some(until),
            t_after + 1,
        ));
        prop_assert_eq!(affected, Ok(vec!["r-before".to_owned(), "r-during".to_owned()]));

        if let Some(rb) = reg.find_record("r-before") {
            prop_assert_eq!(rb.signed_bytes.as_slice(), bytes_before.as_slice());
            prop_assert_eq!(rb.admission_evidence.policy_version, 1);
            prop_assert_eq!(
                &rb.status,
                &RecordStatus::Flagged {
                    flagged_at: t_after + 1,
                    cause: AffectCause::AdmittedBeforeRevocation,
                }
            );
            prop_assert!(rb.status.is_releasable());
            prop_assert_eq!(rb.status.historical_validity(), HistoricalValidity::Indeterminate);
        }
        if let Some(rd) = reg.find_record("r-during") {
            prop_assert_eq!(rd.signed_bytes.as_slice(), bytes_during.as_slice());
            prop_assert_eq!(rd.admission_evidence.policy_version, 2);
            prop_assert_eq!(
                &rd.status,
                &RecordStatus::Quarantined {
                    quarantined_at: t_after + 1,
                    cause: AffectCause::AdmittedUnderRevocation,
                }
            );
            prop_assert!(!rd.status.is_releasable());
            prop_assert_eq!(rd.status.historical_validity(), HistoricalValidity::Indeterminate);
        }
        if let Some(ra) = reg.find_record("r-after") {
            prop_assert_eq!(&ra.status, &RecordStatus::Accepted);
            prop_assert_eq!(ra.status.historical_validity(), HistoricalValidity::Valid);
        }
        if let Some(ro) = reg.find_record("r-other") {
            prop_assert_eq!(&ro.status, &RecordStatus::Accepted);
        }

        // Earlier effective_from escalates r-before from Flagged to Quarantined.
        let escalated = reg.apply_revocation(make_key_revocation(
            "rev-2",
            key_a,
            t_before,
            Some(from),
            t_after + 2,
        ));
        prop_assert_eq!(escalated, Ok(vec!["r-before".to_owned()]));
        if let Some(rb) = reg.find_record("r-before") {
            prop_assert_eq!(rb.signed_bytes.as_slice(), bytes_before.as_slice());
            prop_assert_eq!(
                &rb.status,
                &RecordStatus::Quarantined {
                    quarantined_at: t_after + 2,
                    cause: AffectCause::AdmittedUnderRevocation,
                }
            );
        }
    }

    #[test]
    fn revalidation_by_witness_and_reattestation_enforces_invariants(
        bad_seed in any::<[u8; 32]>(),
        good_seed in any::<[u8; 32]>(),
        admitted_at in 10u64..10_000,
        witness_short in 1u64..=10,
        bytes in prop::collection::vec(any::<u8>(), 1..64),
        sig_flip_idx in 0usize..64,
        flip in 1u8..=u8::MAX,
    ) {
        let bad_sk = SigningKey::from_bytes(&bad_seed);
        let good_sk = SigningKey::from_bytes(&good_seed);
        let bad_vk = bad_sk.verifying_key().to_bytes();
        let good_vk = good_sk.verifying_key().to_bytes();
        prop_assume!(bad_vk != good_vk);

        let mut reg = RevocationRegistry::new();
        prop_assert_eq!(
            reg.admit("r1".to_owned(), bad_vk, "p1".to_owned(), admitted_at, 1, None, bytes.clone()),
            Ok(())
        );
        prop_assert_eq!(
            reg.admit("r2".to_owned(), bad_vk, "p1".to_owned(), admitted_at, 1, None, bytes.clone()),
            Ok(())
        );
        prop_assert_eq!(
            reg.admit("r-clean".to_owned(), good_vk, "p2".to_owned(), admitted_at, 1, None, bytes.clone()),
            Ok(())
        );

        // Accepted record is not eligible for revalidation; unknown id fails.
        prop_assert_eq!(
            reg.revalidate(
                "r-clean",
                &RevalidationEvidence::WitnessedGoodThrough { through: admitted_at },
                admitted_at + 1,
            ),
            Err(RevocationError::NotEligibleForRevalidation("r-clean".to_owned()))
        );
        prop_assert_eq!(
            reg.revalidate(
                "missing",
                &RevalidationEvidence::WitnessedGoodThrough { through: admitted_at },
                admitted_at + 1,
            ),
            Err(RevocationError::UnknownRecord("missing".to_owned()))
        );

        // Quarantine r1 and r2.
        prop_assert_eq!(
            reg.apply_revocation(make_key_revocation("rev-1", bad_vk, admitted_at, None, admitted_at + 1)),
            Ok(vec!["r1".to_owned(), "r2".to_owned()])
        );

        // Witness short of admitted_at fails without clearing.
        let short_through = admitted_at - witness_short;
        prop_assert_eq!(
            reg.revalidate(
                "r1",
                &RevalidationEvidence::WitnessedGoodThrough { through: short_through },
                admitted_at + 2,
            ),
            Err(RevocationError::InsufficientWitness {
                through: short_through,
                admitted_at,
            })
        );
        // Witness covering admitted_at succeeds.
        prop_assert_eq!(
            reg.revalidate(
                "r1",
                &RevalidationEvidence::WitnessedGoodThrough { through: admitted_at },
                admitted_at + 2,
            ),
            Ok(RevalidationMethod::IndependentWitness)
        );
        // Already revalidated cannot be revalidated again.
        prop_assert_eq!(
            reg.revalidate(
                "r1",
                &RevalidationEvidence::WitnessedGoodThrough { through: admitted_at },
                admitted_at + 3,
            ),
            Err(RevocationError::NotEligibleForRevalidation("r1".to_owned()))
        );

        // Reattestation under revoked key fails with AttestingKeyRevoked.
        let bad_sig = bad_sk.sign(&bytes).to_bytes();
        prop_assert_eq!(
            reg.revalidate(
                "r2",
                &RevalidationEvidence::Reattested {
                    key: bad_vk,
                    signature: bad_sig,
                },
                admitted_at + 2,
            ),
            Err(RevocationError::AttestingKeyRevoked)
        );

        // Tampered signature under good key fails with BadAttestationSignature.
        let good_sig = good_sk.sign(&bytes).to_bytes();
        let mut tampered_sig = good_sig;
        tampered_sig[sig_flip_idx] ^= flip;
        prop_assert_eq!(
            reg.revalidate(
                "r2",
                &RevalidationEvidence::Reattested {
                    key: good_vk,
                    signature: tampered_sig,
                },
                admitted_at + 2,
            ),
            Err(RevocationError::BadAttestationSignature)
        );

        // Valid signature under unrevoked key succeeds and preserves bytes.
        prop_assert_eq!(
            reg.revalidate(
                "r2",
                &RevalidationEvidence::Reattested {
                    key: good_vk,
                    signature: good_sig,
                },
                admitted_at + 2,
            ),
            Ok(RevalidationMethod::Reattestation)
        );

        // Summary partition invariant holds.
        let summary = reg.summary_at(admitted_at + 2);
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
        prop_assert_eq!(summary.active_revocations, reg.active_revocations_at(admitted_at + 2));
        prop_assert_eq!(summary.revalidated_records, 2);
        prop_assert_eq!(summary.accepted_records, 1);
    }
}
