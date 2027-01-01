//! Property-based integration tests for `id_sync::federation::slices::b02_key_revocation`.
//!
//! Run 257 audit batch (`id-sync-audit-213108-b02-key-revocation-v1`).
//! Refs #10204, Refs #9110.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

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

fn make_key_revocation(
    record_id: &str,
    key: [u8; 32],
    effective_from: u64,
    effective_until: Option<u64>,
    reason: RevocationReason,
    recorded_at: u64,
) -> RevocationRecord {
    RevocationRecord {
        record_id: record_id.to_owned(),
        subject: RevocationSubject::Key(key),
        effective_from,
        effective_until,
        reason,
        recorded_at,
    }
}

fn make_peer_revocation(
    record_id: &str,
    peer_id: &str,
    effective_from: u64,
    effective_until: Option<u64>,
    reason: RevocationReason,
    recorded_at: u64,
) -> RevocationRecord {
    RevocationRecord {
        record_id: record_id.to_owned(),
        subject: RevocationSubject::Peer(peer_id.to_owned()),
        effective_from,
        effective_until,
        reason,
        recorded_at,
    }
}

proptest! {
    /// Verifies half-open interval semantics `[effective_from, effective_until)`
    /// and `interval_valid` agreement for both bounded and unbounded records.
    #[test]
    fn revocation_record_interval_and_coverage_semantics(
        from in any::<u64>(),
        until_opt in proptest::option::of(any::<u64>()),
        at in any::<u64>(),
        reason in arb_reason(),
    ) {
        let rec = make_key_revocation("rev-interval", [1u8; 32], from, until_opt, reason, 0);
        let expected_valid = until_opt.is_none_or(|until| from < until);
        prop_assert_eq!(rec.interval_valid(), expected_valid);

        let expected_covers = at >= from && until_opt.is_none_or(|until| at < until);
        prop_assert_eq!(rec.covers(at), expected_covers);

        // Start is inclusive whenever interval is valid.
        if expected_valid {
            prop_assert!(rec.covers(from));
        }
        // Bounded end is always exclusive.
        if let Some(until) = until_opt {
            prop_assert!(!rec.covers(until));
        }
    }

    /// Verifies `admission_decision` and `relay_decision` parity, and that
    /// key revocation takes precedence over peer disable when both apply.
    #[test]
    fn decision_parity_and_key_over_peer_precedence(
        key_byte in any::<u8>(),
        peer_idx in 0u8..8u8,
        from_k in 0u64..1000u64,
        span_k in 1u64..500u64,
        from_p in 0u64..1000u64,
        span_p in 1u64..500u64,
        at in 0u64..1600u64,
        revoke_key in any::<bool>(),
        revoke_peer in any::<bool>(),
        reason_k in arb_reason(),
        reason_p in arb_reason(),
    ) {
        let mut reg = RevocationRegistry::new();
        let key = [key_byte; 32];
        let peer = format!("peer-{peer_idx}");

        let key_blocked = if revoke_key {
            let rev =
                make_key_revocation("rev-k", key, from_k, Some(from_k + span_k), reason_k, 10);
            prop_assert!(reg.apply_revocation(rev).is_ok());
            at >= from_k && at < from_k + span_k
        } else {
            false
        };

        let peer_blocked = if revoke_peer {
            let rev = make_peer_revocation(
                "rev-p",
                &peer,
                from_p,
                Some(from_p + span_p),
                reason_p,
                20,
            );
            prop_assert!(reg.apply_revocation(rev).is_ok());
            at >= from_p && at < from_p + span_p
        } else {
            false
        };

        let expected = if key_blocked {
            Decision::Deny(DenyReason::RevokedKey)
        } else if peer_blocked {
            Decision::Deny(DenyReason::DisabledPeer)
        } else {
            Decision::Allow
        };

        prop_assert_eq!(reg.is_key_blocked_at(&key, at), key_blocked);
        prop_assert_eq!(reg.is_peer_blocked_at(&peer, at), peer_blocked);
        prop_assert_eq!(reg.admission_decision(&key, &peer, at), expected);
        prop_assert_eq!(reg.relay_decision(&key, &peer, at), expected);
    }

    /// Verifies `apply_revocation` rejects inverted or degenerate intervals
    /// and duplicate revocation IDs without mutating registry state.
    #[test]
    fn apply_revocation_rejects_inverted_and_duplicate_ids(
        from in 10u64..1000u64,
        back in 0u64..10u64,
        reason in arb_reason(),
    ) {
        let mut reg = RevocationRegistry::new();
        let key = [2u8; 32];
        let until = from - back; // until <= from
        let bad = make_key_revocation("bad-rev", key, from, Some(until), reason, 1);
        let err = reg.apply_revocation(bad);
        prop_assert_eq!(err, Err(RevocationError::InvertedInterval { from, until }));
        prop_assert!(reg.revocations().is_empty());

        let ok_rev = make_key_revocation("dup-id", key, from, Some(from + 5), reason, 2);
        prop_assert!(reg.apply_revocation(ok_rev.clone()).is_ok());
        let dup_err = reg.apply_revocation(ok_rev);
        prop_assert_eq!(dup_err, Err(RevocationError::DuplicateRevocationId("dup-id".to_owned())));
        prop_assert_eq!(reg.revocations().len(), 1);
    }

    /// Verifies sweep behavior across bounded intervals, escalation from
    /// `Flagged` to `Quarantined`, immutability of signed bytes & admission
    /// evidence, and `summary_at` partition invariants.
    #[test]
    fn sweep_bounded_interval_escalation_and_summary_invariants(
        t1 in 0u64..100u64,
        t2 in 100u64..200u64,
        t3 in 200u64..300u64,
        rev1_from in 150u64..250u64,
        rev1_span in 1u64..100u64,
        rev2_from in 0u64..150u64,
        query_at in 0u64..350u64,
        payload in proptest::collection::vec(any::<u8>(), 0..32),
        policy_version in any::<u64>(),
    ) {
        let mut reg = RevocationRegistry::new();
        let key = [9u8; 32];
        let other_key = [10u8; 32];
        let peer = "peer-main";

        prop_assert!(
            reg.admit(
                "r1".to_owned(),
                key,
                peer.to_owned(),
                t1,
                policy_version,
                Some(42),
                payload.clone(),
            )
            .is_ok()
        );
        prop_assert!(
            reg.admit(
                "r2".to_owned(),
                key,
                peer.to_owned(),
                t2,
                policy_version,
                None,
                payload.clone(),
            )
            .is_ok()
        );
        prop_assert!(
            reg.admit(
                "r3".to_owned(),
                key,
                peer.to_owned(),
                t3,
                policy_version,
                None,
                payload.clone(),
            )
            .is_ok()
        );
        prop_assert!(
            reg.admit(
                "other".to_owned(),
                other_key,
                "peer-other".to_owned(),
                t2,
                policy_version,
                None,
                payload.clone(),
            )
            .is_ok()
        );

        let rev1_until = rev1_from + rev1_span;
        let rev1 = make_key_revocation(
            "rev-1",
            key,
            rev1_from,
            Some(rev1_until),
            RevocationReason::AdministrativeDisable,
            500,
        );
        prop_assert!(reg.apply_revocation(rev1).is_ok());

        // Records admitted at or after exclusive `rev1_until` remain Accepted.
        for (id, admitted) in [("r1", t1), ("r2", t2), ("r3", t3)] {
            let rec = reg.find_record(id).expect("admitted record exists");
            prop_assert_eq!(rec.signed_bytes.as_slice(), payload.as_slice());
            prop_assert_eq!(rec.admission_evidence.policy_version, policy_version);
            if admitted >= rev1_until {
                prop_assert_eq!(&rec.status, &RecordStatus::Accepted);
                prop_assert!(rec.status.is_releasable());
                prop_assert_eq!(rec.status.historical_validity(), HistoricalValidity::Valid);
            } else if admitted >= rev1_from {
                prop_assert_eq!(
                    &rec.status,
                    &RecordStatus::Quarantined {
                        quarantined_at: 500,
                        cause: AffectCause::AdmittedUnderRevocation,
                    }
                );
                prop_assert!(!rec.status.is_releasable());
                prop_assert_eq!(
                    rec.status.historical_validity(),
                    HistoricalValidity::Indeterminate
                );
            } else {
                prop_assert_eq!(
                    &rec.status,
                    &RecordStatus::Flagged {
                        flagged_at: 500,
                        cause: AffectCause::AdmittedBeforeRevocation,
                    }
                );
                prop_assert!(rec.status.is_releasable());
                prop_assert_eq!(
                    rec.status.historical_validity(),
                    HistoricalValidity::Indeterminate
                );
            }
        }

        // Unrelated subject record is untouched.
        let other = reg.find_record("other").expect("other record exists");
        prop_assert_eq!(&other.status, &RecordStatus::Accepted);

        // Apply an earlier indefinite revocation: flagged records admitted
        // at or after `rev2_from` escalate to Quarantined.
        let rev2 = make_key_revocation(
            "rev-2",
            key,
            rev2_from,
            None,
            RevocationReason::KeyCompromise,
            600,
        );
        prop_assert!(reg.apply_revocation(rev2).is_ok());

        for (id, admitted) in [("r1", t1), ("r2", t2), ("r3", t3)] {
            let rec = reg.find_record(id).expect("admitted record exists");
            prop_assert_eq!(rec.signed_bytes.as_slice(), payload.as_slice());
            if admitted >= rev2_from {
                let is_quarantined = matches!(rec.status, RecordStatus::Quarantined { .. });
                prop_assert!(is_quarantined);
            } else {
                let is_flagged = matches!(rec.status, RecordStatus::Flagged { .. });
                prop_assert!(is_flagged);
            }
        }

        // Summary partition invariant always holds.
        let summary = reg.summary_at(query_at);
        prop_assert_eq!(summary.total_revocations, reg.revocations().len());
        prop_assert_eq!(summary.active_revocations, reg.active_revocations_at(query_at));
        prop_assert_eq!(summary.total_records, reg.records().len());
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

    /// Verifies `revalidate` witness boundary (`through >= admitted_at`),
    /// unknown-record errors, and non-eligibility after clearing.
    #[test]
    fn revalidate_witness_boundary_and_eligibility(
        admitted_at in 1u64..1000u64,
        rev_from in 0u64..1500u64,
        through in 0u64..1500u64,
        now in 0u64..2000u64,
    ) {
        let mut reg = RevocationRegistry::new();
        let key = [3u8; 32];
        prop_assert!(
            reg.admit(
                "rec-1".to_owned(),
                key,
                "p1".to_owned(),
                admitted_at,
                7,
                None,
                b"sig".to_vec(),
            )
            .is_ok()
        );

        // Accepted record is not eligible for revalidation.
        let accepted_err = reg.revalidate(
            "rec-1",
            &RevalidationEvidence::WitnessedGoodThrough { through: u64::MAX },
            now,
        );
        prop_assert_eq!(
            accepted_err,
            Err(RevocationError::NotEligibleForRevalidation("rec-1".to_owned()))
        );

        // Unknown record returns UnknownRecord.
        let unknown_err = reg.revalidate(
            "missing",
            &RevalidationEvidence::WitnessedGoodThrough { through: u64::MAX },
            now,
        );
        prop_assert_eq!(unknown_err, Err(RevocationError::UnknownRecord("missing".to_owned())));

        let rev = make_key_revocation(
            "rev-1",
            key,
            rev_from,
            None,
            RevocationReason::KeyCompromise,
            50,
        );
        prop_assert!(reg.apply_revocation(rev).is_ok());

        let result = reg.revalidate(
            "rec-1",
            &RevalidationEvidence::WitnessedGoodThrough { through },
            now,
        );
        if through < admitted_at {
            prop_assert_eq!(
                result,
                Err(RevocationError::InsufficientWitness {
                    through,
                    admitted_at,
                })
            );
            let rec = reg.find_record("rec-1").expect("record remains");
            let not_revalidated = !matches!(rec.status, RecordStatus::Revalidated { .. });
            prop_assert!(not_revalidated);
        } else {
            prop_assert_eq!(result, Ok(RevalidationMethod::IndependentWitness));
            let rec = reg.find_record("rec-1").expect("record remains");
            prop_assert_eq!(
                &rec.status,
                &RecordStatus::Revalidated {
                    revalidated_at: now,
                    method: RevalidationMethod::IndependentWitness,
                }
            );
            prop_assert!(rec.status.is_releasable());
            prop_assert_eq!(rec.status.historical_validity(), HistoricalValidity::Valid);

            // Second revalidation fails as already cleared.
            let second = reg.revalidate(
                "rec-1",
                &RevalidationEvidence::WitnessedGoodThrough { through },
                now,
            );
            prop_assert_eq!(
                second,
                Err(RevocationError::NotEligibleForRevalidation("rec-1".to_owned()))
            );
        }
    }
}
