//! Property-based audit tests for `id_sync::federation::slices::b02_key_revocation`
//! (Crate Audit 1A `id-sync`, Run `20261231-1816`; `Refs #4406`, `Refs #25105`).
//!
//! Covers half-open revocation interval validation, admission/relay decision
//! precedence (`RevokedKey` before `DisabledPeer`), retrospective sweep
//! flagging/quarantine/escalation without mutating signed bytes, explicit
//! revalidation via independent witness or Ed25519 re-attestation, and
//! `summary_at` partition invariants.

#![allow(clippy::unwrap_used, clippy::expect_used)]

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

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    #[test]
    fn revocation_interval_validation_bounds_and_duplicate_rejection(
        key in any::<[u8; 32]>(),
        from in 10u64..10_000,
        span in 1u64..5_000,
        reason in arb_reason(),
    ) {
        let until = from + span;
        let bounded = RevocationRecord {
            record_id: "rev-bounded".to_owned(),
            subject: RevocationSubject::Key(key),
            effective_from: from,
            effective_until: Some(until),
            reason,
            recorded_at: until + 1,
        };
        prop_assert!(bounded.interval_valid());
        prop_assert!(!bounded.covers(from - 1));
        prop_assert!(bounded.covers(from));
        prop_assert!(bounded.covers(until - 1));
        prop_assert!(!bounded.covers(until));

        // Inverted or zero-width interval is rejected before mutation.
        let inverted = RevocationRecord {
            record_id: "rev-bad".to_owned(),
            subject: RevocationSubject::Key(key),
            effective_from: from,
            effective_until: Some(from),
            reason,
            recorded_at: from,
        };
        prop_assert!(!inverted.interval_valid());

        let mut reg = RevocationRegistry::new();
        prop_assert_eq!(
            reg.apply_revocation(inverted),
            Err(RevocationError::InvertedInterval { from, until: from })
        );
        prop_assert!(reg.revocations().is_empty());

        prop_assert_eq!(reg.apply_revocation(bounded.clone()), Ok(Vec::new()));
        prop_assert_eq!(
            reg.apply_revocation(bounded),
            Err(RevocationError::DuplicateRevocationId("rev-bounded".to_owned()))
        );
        prop_assert_eq!(reg.revocations().len(), 1);
        prop_assert_eq!(reg.active_revocations_at(from), 1);
        prop_assert_eq!(reg.active_revocations_at(until), 0);
    }

    #[test]
    fn admission_and_relay_decisions_enforce_key_before_peer_precedence(
        key in any::<[u8; 32]>(),
        other_key in any::<[u8; 32]>(),
        t0 in 100u64..10_000,
        span in 10u64..1_000,
        payload in prop::collection::vec(any::<u8>(), 1..=64),
    ) {
        prop_assume!(key != other_key);

        let mut reg = RevocationRegistry::new();
        prop_assert_eq!(reg.admission_decision(&key, "peer-a", t0), Decision::Allow);
        prop_assert_eq!(reg.relay_decision(&key, "peer-a", t0), Decision::Allow);

        // Disable peer-a first -> DisabledPeer for any key via peer-a.
        reg.apply_revocation(RevocationRecord {
            record_id: "rev-peer".to_owned(),
            subject: RevocationSubject::Peer("peer-a".to_owned()),
            effective_from: t0,
            effective_until: Some(t0 + span),
            reason: RevocationReason::PeerCompromise,
            recorded_at: t0,
        })
        .unwrap();

        prop_assert_eq!(
            reg.admission_decision(&key, "peer-a", t0),
            Decision::Deny(DenyReason::DisabledPeer)
        );
        prop_assert_eq!(
            reg.relay_decision(&key, "peer-a", t0),
            Decision::Deny(DenyReason::DisabledPeer)
        );
        prop_assert_eq!(
            reg.admit("r-peer-blocked".to_owned(), key, "peer-a".to_owned(), t0, 1, None, payload.clone()),
            Err(RevocationError::DisabledPeer)
        );

        // Also revoke key -> RevokedKey takes precedence over DisabledPeer.
        reg.apply_revocation(RevocationRecord {
            record_id: "rev-key".to_owned(),
            subject: RevocationSubject::Key(key),
            effective_from: t0,
            effective_until: None,
            reason: RevocationReason::KeyCompromise,
            recorded_at: t0,
        })
        .unwrap();

        prop_assert_eq!(
            reg.admission_decision(&key, "peer-a", t0),
            Decision::Deny(DenyReason::RevokedKey)
        );
        prop_assert_eq!(
            reg.relay_decision(&key, "peer-a", t0),
            Decision::Deny(DenyReason::RevokedKey)
        );
        prop_assert_eq!(
            reg.admit("r-key-blocked".to_owned(), key, "peer-a".to_owned(), t0, 1, None, payload.clone()),
            Err(RevocationError::RevokedKey)
        );

        // Unrelated key via peer-b is still allowed; duplicate record id is refused.
        prop_assert_eq!(
            reg.admit("r-ok".to_owned(), other_key, "peer-b".to_owned(), t0, 2, None, payload.clone()),
            Ok(())
        );
        prop_assert_eq!(
            reg.admit("r-ok".to_owned(), other_key, "peer-b".to_owned(), t0 + 1, 2, None, payload),
            Err(RevocationError::DuplicateRecordId("r-ok".to_owned()))
        );
    }

    #[test]
    fn apply_revocation_sweep_flags_quarantines_escalates_and_preserves_bytes(
        key in any::<[u8; 32]>(),
        other_key in any::<[u8; 32]>(),
        t_early in 10u64..1_000,
        dt1 in 10u64..500,
        dt2 in 10u64..500,
        bytes_early in prop::collection::vec(any::<u8>(), 1..=48),
        bytes_mid in prop::collection::vec(any::<u8>(), 1..=48),
        bytes_late in prop::collection::vec(any::<u8>(), 1..=48),
    ) {
        prop_assume!(key != other_key);
        let t_mid = t_early + dt1;
        let t_late = t_mid + dt2;

        let mut reg = RevocationRegistry::new();
        reg.admit("r-early".to_owned(), key, "p1".to_owned(), t_early, 1, Some(1), bytes_early.clone()).unwrap();
        reg.admit("r-mid".to_owned(), key, "p1".to_owned(), t_mid, 1, Some(2), bytes_mid.clone()).unwrap();
        reg.admit("r-late".to_owned(), key, "p1".to_owned(), t_late, 1, Some(3), bytes_late.clone()).unwrap();
        reg.admit("r-other".to_owned(), other_key, "p2".to_owned(), t_mid, 1, None, b"other".to_vec()).unwrap();

        // Bounded revocation covering [t_mid, t_late):
        // r-early (< t_mid) -> Flagged; r-mid (in [t_mid, t_late)) -> Quarantined;
        // r-late (>= t_late) and r-other (different subject) -> untouched Accepted.
        let affected = reg
            .apply_revocation(RevocationRecord {
                record_id: "rev-1".to_owned(),
                subject: RevocationSubject::Key(key),
                effective_from: t_mid,
                effective_until: Some(t_late),
                reason: RevocationReason::KeyCompromise,
                recorded_at: t_late + 5,
            })
            .unwrap();
        prop_assert_eq!(affected, vec!["r-early".to_owned(), "r-mid".to_owned()]);

        let rec_early = reg.find_record("r-early").unwrap();
        prop_assert_eq!(
            &rec_early.status,
            &RecordStatus::Flagged {
                flagged_at: t_late + 5,
                cause: AffectCause::AdmittedBeforeRevocation,
            }
        );
        prop_assert!(rec_early.status.is_releasable());
        prop_assert_eq!(rec_early.status.historical_validity(), HistoricalValidity::Indeterminate);
        prop_assert_eq!(&rec_early.signed_bytes, &bytes_early);

        let rec_mid = reg.find_record("r-mid").unwrap();
        prop_assert_eq!(
            &rec_mid.status,
            &RecordStatus::Quarantined {
                quarantined_at: t_late + 5,
                cause: AffectCause::AdmittedUnderRevocation,
            }
        );
        prop_assert!(!rec_mid.status.is_releasable());
        prop_assert_eq!(rec_mid.status.historical_validity(), HistoricalValidity::Indeterminate);
        prop_assert_eq!(&rec_mid.signed_bytes, &bytes_mid);

        prop_assert_eq!(
            &reg.find_record("r-late").unwrap().status,
            &RecordStatus::Accepted
        );
        prop_assert_eq!(
            &reg.find_record("r-other").unwrap().status,
            &RecordStatus::Accepted
        );

        // Earlier revocation covering t_early escalates Flagged r-early -> Quarantined.
        let escalated = reg
            .apply_revocation(RevocationRecord {
                record_id: "rev-2".to_owned(),
                subject: RevocationSubject::Key(key),
                effective_from: t_early,
                effective_until: Some(t_mid),
                reason: RevocationReason::KeyCompromise,
                recorded_at: t_late + 10,
            })
            .unwrap();
        prop_assert_eq!(escalated, vec!["r-early".to_owned()]);
        prop_assert_eq!(
            &reg.find_record("r-early").unwrap().status,
            &RecordStatus::Quarantined {
                quarantined_at: t_late + 10,
                cause: AffectCause::AdmittedUnderRevocation,
            }
        );
        prop_assert_eq!(&reg.find_record("r-early").unwrap().signed_bytes, &bytes_early);
    }

    #[test]
    fn revalidation_by_witness_and_reattestation_invariants(
        bad_seed in any::<[u8; 32]>(),
        good_seed in any::<[u8; 32]>(),
        admitted_at in 100u64..10_000,
        bytes_a in prop::collection::vec(any::<u8>(), 1..=64),
        bytes_b in prop::collection::vec(any::<u8>(), 1..=64),
    ) {
        prop_assume!(bad_seed != good_seed);
        let bad_sk = SigningKey::from_bytes(&bad_seed);
        let bad_vk = bad_sk.verifying_key().to_bytes();
        let good_sk = SigningKey::from_bytes(&good_seed);
        let good_vk = good_sk.verifying_key().to_bytes();

        let mut reg = RevocationRegistry::new();
        reg.admit("r-wit".to_owned(), bad_vk, "p1".to_owned(), admitted_at, 1, None, bytes_a.clone()).unwrap();
        reg.admit("r-att".to_owned(), bad_vk, "p1".to_owned(), admitted_at, 1, None, bytes_b.clone()).unwrap();
        reg.admit("r-clean".to_owned(), good_vk, "p2".to_owned(), admitted_at, 1, None, b"clean".to_vec()).unwrap();

        // Accepted record and unknown record cannot be revalidated.
        prop_assert_eq!(
            reg.revalidate("r-clean", &RevalidationEvidence::WitnessedGoodThrough { through: admitted_at }, admitted_at),
            Err(RevocationError::NotEligibleForRevalidation("r-clean".to_owned()))
        );
        prop_assert_eq!(
            reg.revalidate("missing", &RevalidationEvidence::WitnessedGoodThrough { through: admitted_at }, admitted_at),
            Err(RevocationError::UnknownRecord("missing".to_owned()))
        );

        // Quarantine bad_vk records.
        reg.apply_revocation(RevocationRecord {
            record_id: "rev-bad".to_owned(),
            subject: RevocationSubject::Key(bad_vk),
            effective_from: admitted_at,
            effective_until: None,
            reason: RevocationReason::KeyCompromise,
            recorded_at: admitted_at + 1,
        })
        .unwrap();

        // Insufficient witness fails; exact admitted_at witness succeeds.
        prop_assert_eq!(
            reg.revalidate("r-wit", &RevalidationEvidence::WitnessedGoodThrough { through: admitted_at - 1 }, admitted_at + 2),
            Err(RevocationError::InsufficientWitness {
                through: admitted_at - 1,
                admitted_at,
            })
        );
        prop_assert_eq!(
            reg.revalidate("r-wit", &RevalidationEvidence::WitnessedGoodThrough { through: admitted_at }, admitted_at + 2),
            Ok(RevalidationMethod::IndependentWitness)
        );
        let cleared_wit = reg.find_record("r-wit").unwrap();
        prop_assert!(cleared_wit.status.is_releasable());
        prop_assert_eq!(cleared_wit.status.historical_validity(), HistoricalValidity::Valid);
        prop_assert_eq!(&cleared_wit.signed_bytes, &bytes_a);

        // Already revalidated record rejects second revalidation.
        prop_assert_eq!(
            reg.revalidate("r-wit", &RevalidationEvidence::WitnessedGoodThrough { through: admitted_at }, admitted_at + 3),
            Err(RevocationError::NotEligibleForRevalidation("r-wit".to_owned()))
        );

        // Reattestation under revoked bad_vk fails with AttestingKeyRevoked.
        let bad_sig = bad_sk.sign(&bytes_b).to_bytes();
        prop_assert_eq!(
            reg.revalidate(
                "r-att",
                &RevalidationEvidence::Reattested {
                    key: bad_vk,
                    signature: bad_sig,
                },
                admitted_at + 4,
            ),
            Err(RevocationError::AttestingKeyRevoked)
        );

        // Tampered signature under good_vk fails with BadAttestationSignature.
        let mut tampered_sig = good_sk.sign(&bytes_b).to_bytes();
        tampered_sig[0] ^= 0x01;
        prop_assert_eq!(
            reg.revalidate(
                "r-att",
                &RevalidationEvidence::Reattested {
                    key: good_vk,
                    signature: tampered_sig,
                },
                admitted_at + 4,
            ),
            Err(RevocationError::BadAttestationSignature)
        );

        // Valid signature under unrevoked good_vk clears r-att.
        let valid_sig = good_sk.sign(&bytes_b).to_bytes();
        prop_assert_eq!(
            reg.revalidate(
                "r-att",
                &RevalidationEvidence::Reattested {
                    key: good_vk,
                    signature: valid_sig,
                },
                admitted_at + 5,
            ),
            Ok(RevalidationMethod::Reattestation)
        );
        prop_assert_eq!(&reg.find_record("r-att").unwrap().signed_bytes, &bytes_b);
    }

    #[test]
    fn summary_at_partitions_total_records_and_matches_helpers(
        key in any::<[u8; 32]>(),
        other_key in any::<[u8; 32]>(),
        times in prop::collection::vec(10u64..500, 1..=8),
        cutoff in 50u64..400,
        query_at in 0u64..600,
    ) {
        prop_assume!(key != other_key);
        let mut reg = RevocationRegistry::new();
        for (idx, &t) in times.iter().enumerate() {
            let k = if idx % 2 == 0 { key } else { other_key };
            reg.admit(
                format!("rec-{idx}"),
                k,
                "p".to_owned(),
                t,
                1,
                None,
                vec![u8::try_from(idx).unwrap()],
            )
            .unwrap();
        }
        reg.apply_revocation(RevocationRecord {
            record_id: "rev-cut".to_owned(),
            subject: RevocationSubject::Key(key),
            effective_from: cutoff,
            effective_until: Some(cutoff + 100),
            reason: RevocationReason::AdministrativeDisable,
            recorded_at: cutoff + 1,
        })
        .unwrap();

        let summary = reg.summary_at(query_at);
        prop_assert_eq!(summary.total_records, times.len());
        prop_assert_eq!(
            summary.accepted_records
                + summary.flagged_records
                + summary.quarantined_records
                + summary.revalidated_records,
            summary.total_records
        );
        prop_assert_eq!(summary.quarantined_records, reg.quarantined_count());
        prop_assert_eq!(
            summary.total_records - summary.quarantined_records,
            reg.releasable_count()
        );
        prop_assert_eq!(summary.active_revocations, reg.active_revocations_at(query_at));
        prop_assert_eq!(summary.total_revocations, 1);
    }
}
