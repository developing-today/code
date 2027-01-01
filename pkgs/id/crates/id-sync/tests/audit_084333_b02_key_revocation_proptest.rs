//! Property-based tests for `federation::slices::b02_key_revocation` interval bounds,
//! admission/relay decision parity, quarantine sweep escalation, witness revalidation,
//! and Ed25519 re-attestation invariants.
//!
//! Run 172 audit batch (`id-sync-audit-084333-b02-key-revocation-v1`).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ed25519_dalek::{Signer as _, SigningKey};
use id_sync::federation::slices::b02_key_revocation::{
    AffectCause, Decision, DenyReason, HistoricalValidity, RecordStatus, RevalidationEvidence,
    RevalidationMethod, RevocationError, RevocationReason, RevocationRecord, RevocationRegistry,
    RevocationSubject,
};
use proptest::prelude::*;

proptest! {
    #[test]
    fn prop_revocation_interval_bounds_and_covers_semantics(
        key in any::<[u8; 32]>(),
        from in 0u64..10_000,
        until in 0u64..10_000,
        at in 0u64..10_000,
    ) {
        let bounded = RevocationRecord {
            record_id: "rev-bounded".to_owned(),
            subject: RevocationSubject::Key(key),
            effective_from: from,
            effective_until: Some(until),
            reason: RevocationReason::AdministrativeDisable,
            recorded_at: from,
        };
        prop_assert_eq!(bounded.interval_valid(), from < until);
        prop_assert_eq!(bounded.covers(at), at >= from && at < until);

        let mut reg = RevocationRegistry::new();
        if from < until {
            prop_assert!(reg.apply_revocation(bounded).is_ok());
            prop_assert_eq!(reg.is_key_blocked_at(&key, at), at >= from && at < until);
            prop_assert_eq!(reg.active_revocations_at(at), usize::from(at >= from && at < until));
        } else {
            prop_assert_eq!(
                reg.apply_revocation(bounded),
                Err(RevocationError::InvertedInterval { from, until })
            );
            prop_assert!(reg.revocations().is_empty());
        }

        let open_ended = RevocationRecord {
            record_id: "rev-open".to_owned(),
            subject: RevocationSubject::Key(key),
            effective_from: from,
            effective_until: None,
            reason: RevocationReason::KeyCompromise,
            recorded_at: from,
        };
        prop_assert!(open_ended.interval_valid());
        prop_assert_eq!(open_ended.covers(at), at >= from);
    }

    #[test]
    fn prop_admission_and_relay_decisions_match_and_key_precedes_peer(
        key in any::<[u8; 32]>(),
        peer in "peer-[a-z0-9]{1,8}",
        key_from in 10u64..500,
        key_len in 1u64..500,
        peer_from in 10u64..500,
        peer_len in 1u64..500,
        at in 0u64..1_200,
    ) {
        let mut reg = RevocationRegistry::new();
        reg.apply_revocation(RevocationRecord {
            record_id: "rev-key".to_owned(),
            subject: RevocationSubject::Key(key),
            effective_from: key_from,
            effective_until: Some(key_from + key_len),
            reason: RevocationReason::KeyCompromise,
            recorded_at: key_from,
        })
        .unwrap();
        reg.apply_revocation(RevocationRecord {
            record_id: "rev-peer".to_owned(),
            subject: RevocationSubject::Peer(peer.clone()),
            effective_from: peer_from,
            effective_until: Some(peer_from + peer_len),
            reason: RevocationReason::PeerCompromise,
            recorded_at: peer_from,
        })
        .unwrap();

        let key_blocked = at >= key_from && at < key_from + key_len;
        let peer_blocked = at >= peer_from && at < peer_from + peer_len;
        let expected = if key_blocked {
            Decision::Deny(DenyReason::RevokedKey)
        } else if peer_blocked {
            Decision::Deny(DenyReason::DisabledPeer)
        } else {
            Decision::Allow
        };

        prop_assert_eq!(reg.admission_decision(&key, &peer, at), expected);
        prop_assert_eq!(reg.relay_decision(&key, &peer, at), expected);

        let admit_res = reg.admit(
            "rec-1".to_owned(),
            key,
            peer,
            at,
            1,
            None,
            b"payload".to_vec(),
        );
        match expected {
            Decision::Allow => {
                prop_assert_eq!(admit_res, Ok(()));
                prop_assert_eq!(reg.records().len(), 1);
            }
            Decision::Deny(DenyReason::RevokedKey) => {
                prop_assert_eq!(admit_res, Err(RevocationError::RevokedKey));
                prop_assert!(reg.records().is_empty());
            }
            Decision::Deny(DenyReason::DisabledPeer) => {
                prop_assert_eq!(admit_res, Err(RevocationError::DisabledPeer));
                prop_assert!(reg.records().is_empty());
            }
        }
    }

    #[test]
    fn prop_sweep_flags_prior_quarantines_during_and_escalates_upward(
        key in any::<[u8; 32]>(),
        other_key in any::<[u8; 32]>(),
        t_early in 10u64..100,
        t_mid in 200u64..300,
        t_late in 400u64..500,
        payload in prop::collection::vec(any::<u8>(), 1..32),
    ) {
        prop_assume!(key != other_key);
        let mut reg = RevocationRegistry::new();
        reg.admit("r-early".into(), key, "p1".into(), t_early, 1, Some(9999), payload.clone())
            .unwrap();
        reg.admit("r-mid".into(), key, "p1".into(), t_mid, 2, None, payload.clone())
            .unwrap();
        reg.admit("r-late".into(), key, "p1".into(), t_late, 3, None, payload.clone())
            .unwrap();
        reg.admit("r-other".into(), other_key, "p2".into(), t_mid, 4, None, payload.clone())
            .unwrap();

        let affected = reg
            .apply_revocation(RevocationRecord {
                record_id: "rev-1".into(),
                subject: RevocationSubject::Key(key),
                effective_from: 150,
                effective_until: Some(350),
                reason: RevocationReason::KeyCompromise,
                recorded_at: 360,
            })
            .unwrap();
        prop_assert_eq!(affected, vec!["r-early".to_owned(), "r-mid".to_owned()]);

        let early = reg.find_record("r-early").unwrap();
        prop_assert_eq!(
            &early.status,
            &RecordStatus::Flagged {
                flagged_at: 360,
                cause: AffectCause::AdmittedBeforeRevocation,
            }
        );
        prop_assert!(early.status.is_releasable());
        prop_assert_eq!(early.status.historical_validity(), HistoricalValidity::Indeterminate);
        prop_assert_eq!(&early.signed_bytes, &payload);

        let mid = reg.find_record("r-mid").unwrap();
        prop_assert_eq!(
            &mid.status,
            &RecordStatus::Quarantined {
                quarantined_at: 360,
                cause: AffectCause::AdmittedUnderRevocation,
            }
        );
        prop_assert!(!mid.status.is_releasable());
        prop_assert_eq!(mid.status.historical_validity(), HistoricalValidity::Indeterminate);

        // Record admitted after bounded `until` and unrelated subject stay Accepted
        prop_assert_eq!(&reg.find_record("r-late").unwrap().status, &RecordStatus::Accepted);
        prop_assert_eq!(&reg.find_record("r-other").unwrap().status, &RecordStatus::Accepted);

        // Wider earlier revocation escalates Flagged -> Quarantined
        let escalated = reg
            .apply_revocation(RevocationRecord {
                record_id: "rev-2".into(),
                subject: RevocationSubject::Key(key),
                effective_from: 0,
                effective_until: Some(150),
                reason: RevocationReason::KeyCompromise,
                recorded_at: 370,
            })
            .unwrap();
        prop_assert_eq!(escalated, vec!["r-early".to_owned()]);
        prop_assert!(matches!(
            reg.find_record("r-early").unwrap().status,
            RecordStatus::Quarantined {
                quarantined_at: 370,
                cause: AffectCause::AdmittedUnderRevocation,
            }
        ), "expected r-early quarantined at 370 under revocation");
    }

    #[test]
    fn prop_witness_revalidation_boundary_and_one_shot_clearance(
        key in any::<[u8; 32]>(),
        admitted_at in 50u64..500,
        through in 0u64..1_000,
        payload in prop::collection::vec(any::<u8>(), 1..32),
    ) {
        let mut reg = RevocationRegistry::new();
        reg.admit("r1".into(), key, "peer-a".into(), admitted_at, 7, None, payload.clone())
            .unwrap();
        reg.apply_revocation(RevocationRecord {
            record_id: "rev-1".into(),
            subject: RevocationSubject::Key(key),
            effective_from: 0,
            effective_until: None,
            reason: RevocationReason::KeyCompromise,
            recorded_at: admitted_at + 10,
        })
        .unwrap();

        let res = reg.revalidate(
            "r1",
            &RevalidationEvidence::WitnessedGoodThrough { through },
            admitted_at + 20,
        );
        if through < admitted_at {
            prop_assert_eq!(
                res,
                Err(RevocationError::InsufficientWitness {
                    through,
                    admitted_at,
                })
            );
            prop_assert_eq!(reg.quarantined_count(), 1);
            prop_assert_eq!(reg.releasable_count(), 0);
        } else {
            prop_assert_eq!(res, Ok(RevalidationMethod::IndependentWitness));
            let rec = reg.find_record("r1").unwrap();
            prop_assert!(rec.status.is_releasable());
            prop_assert_eq!(rec.status.historical_validity(), HistoricalValidity::Valid);
            prop_assert_eq!(&rec.signed_bytes, &payload);
            prop_assert_eq!(rec.admission_evidence.policy_version, 7);
            // Already Revalidated cannot be revalidated again
            prop_assert_eq!(
                reg.revalidate(
                    "r1",
                    &RevalidationEvidence::WitnessedGoodThrough { through },
                    admitted_at + 25,
                ),
                Err(RevocationError::NotEligibleForRevalidation("r1".to_owned()))
            );
        }
    }

    #[test]
    fn prop_reattestation_verifies_ed25519_and_checks_attesting_key_status(
        orig_key in any::<[u8; 32]>(),
        attest_seed in any::<[u8; 32]>(),
        payload in prop::collection::vec(any::<u8>(), 1..48),
        flip_idx in 0usize..64,
    ) {
        let attest_sk = SigningKey::from_bytes(&attest_seed);
        let attest_vk = attest_sk.verifying_key().to_bytes();
        prop_assume!(attest_vk != orig_key);

        let mut reg = RevocationRegistry::new();
        reg.admit("r1".into(), orig_key, "peer-a".into(), 100, 1, None, payload.clone())
            .unwrap();
        reg.apply_revocation(RevocationRecord {
            record_id: "rev-orig".into(),
            subject: RevocationSubject::Key(orig_key),
            effective_from: 50,
            effective_until: None,
            reason: RevocationReason::KeyCompromise,
            recorded_at: 110,
        })
        .unwrap();

        let sig = attest_sk.sign(&payload).to_bytes();
        let mut bad_sig = sig;
        bad_sig[flip_idx] ^= 0x01;
        prop_assert_eq!(
            reg.revalidate(
                "r1",
                &RevalidationEvidence::Reattested {
                    key: attest_vk,
                    signature: bad_sig,
                },
                120,
            ),
            Err(RevocationError::BadAttestationSignature)
        );

        // Temporarily revoke the attesting key on 115..130
        reg.apply_revocation(RevocationRecord {
            record_id: "rev-attest".into(),
            subject: RevocationSubject::Key(attest_vk),
            effective_from: 115,
            effective_until: Some(130),
            reason: RevocationReason::AdministrativeDisable,
            recorded_at: 115,
        })
        .unwrap();
        prop_assert_eq!(
            reg.revalidate(
                "r1",
                &RevalidationEvidence::Reattested {
                    key: attest_vk,
                    signature: sig,
                },
                120,
            ),
            Err(RevocationError::AttestingKeyRevoked)
        );

        // Once attesting key's disable window ends at 130, re-attestation succeeds
        prop_assert_eq!(
            reg.revalidate(
                "r1",
                &RevalidationEvidence::Reattested {
                    key: attest_vk,
                    signature: sig,
                },
                130,
            ),
            Ok(RevalidationMethod::Reattestation)
        );
        let summary = reg.summary_at(130);
        prop_assert_eq!(summary.total_records, 1);
        prop_assert_eq!(summary.quarantined_records, 0);
        prop_assert_eq!(summary.revalidated_records, 1);
    }
}
