//! Property-based invariants for `id_sync::federation::slices::b02_key_revocation`
//! (Refs #10204, #9110, #4406).
//!
//! Strictly additive integration test suite with zero fallible-aborting helpers.
//! Covers `RevocationRecord` half-open intervals, admission/relay decision parity
//! and key-over-peer precedence, sweep classification (`Flagged` vs `Quarantined`
//! vs untouched), one-way escalation without de-escalation, witness and Ed25519
//! re-attestation revalidation, post-revalidation immunity, and randomized
//! `RevocationSummary` accounting invariants.

use ed25519_dalek::{Signer, SigningKey};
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

fn key_from_seed(seed: [u8; 32]) -> (SigningKey, [u8; 32]) {
    let sk = SigningKey::from_bytes(&seed);
    let vk = sk.verifying_key().to_bytes();
    (sk, vk)
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    #[test]
    fn prop_revocation_record_half_open_interval_and_validation(
        key in any::<[u8; 32]>(),
        from in 0u64..10_000,
        until in 0u64..10_000,
        at in 0u64..10_000,
        reason in arb_reason(),
    ) {
        prop_assert!(!reason.to_string().is_empty());

        let bounded = RevocationRecord {
            record_id: "rev-b".to_string(),
            subject: RevocationSubject::Key(key),
            effective_from: from,
            effective_until: Some(until),
            reason,
            recorded_at: from,
        };
        prop_assert_eq!(bounded.interval_valid(), from < until);
        prop_assert_eq!(bounded.covers(at), at >= from && at < until);

        let indefinite = RevocationRecord {
            record_id: "rev-i".to_string(),
            subject: RevocationSubject::Key(key),
            effective_from: from,
            effective_until: None,
            reason,
            recorded_at: from,
        };
        prop_assert!(indefinite.interval_valid());
        prop_assert_eq!(indefinite.covers(at), at >= from);

        let mut reg = RevocationRegistry::new();
        if from >= until {
            let err = reg.apply_revocation(bounded);
            prop_assert_eq!(
                err.clone(),
                Err(RevocationError::InvertedInterval { from, until })
            );
            if let Err(e) = err {
                prop_assert!(!e.to_string().is_empty());
            }
            prop_assert!(reg.revocations().is_empty());
        } else {
            prop_assert!(reg.apply_revocation(bounded.clone()).is_ok());
            prop_assert_eq!(
                reg.apply_revocation(bounded),
                Err(RevocationError::DuplicateRevocationId("rev-b".to_string()))
            );
        }
    }

    #[test]
    fn prop_admission_and_relay_decision_parity_and_key_precedence(
        key in any::<[u8; 32]>(),
        from in 100u64..5_000,
        span in 1u64..500,
        reason_k in arb_reason(),
        reason_p in arb_reason(),
    ) {
        let until = from.saturating_add(span);
        let mut reg = RevocationRegistry::new();
        let peer = "peer-alpha".to_string();

        // Initially allowed.
        prop_assert_eq!(reg.admission_decision(&key, &peer, from), Decision::Allow);
        prop_assert_eq!(reg.relay_decision(&key, &peer, from), Decision::Allow);

        // Disable peer only on [from, until).
        prop_assert!(reg
            .apply_revocation(RevocationRecord {
                record_id: "rev-peer".to_string(),
                subject: RevocationSubject::Peer(peer.clone()),
                effective_from: from,
                effective_until: Some(until),
                reason: reason_p,
                recorded_at: from,
            })
            .is_ok(), "assertion failed");
        prop_assert_eq!(
            reg.admission_decision(&key, &peer, from),
            Decision::Deny(DenyReason::DisabledPeer)
        );
        prop_assert_eq!(
            reg.relay_decision(&key, &peer, from),
            Decision::Deny(DenyReason::DisabledPeer)
        );
        prop_assert_eq!(
            reg.admit("r-peer".to_string(), key, peer.clone(), from, 1, None, b"p".to_vec()),
            Err(RevocationError::DisabledPeer)
        );

        // Also revoke key on [from, until): key reason takes precedence over peer.
        prop_assert!(reg
            .apply_revocation(RevocationRecord {
                record_id: "rev-key".to_string(),
                subject: RevocationSubject::Key(key),
                effective_from: from,
                effective_until: Some(until),
                reason: reason_k,
                recorded_at: from,
            })
            .is_ok(), "assertion failed");
        prop_assert_eq!(
            reg.admission_decision(&key, &peer, from),
            Decision::Deny(DenyReason::RevokedKey)
        );
        prop_assert_eq!(
            reg.relay_decision(&key, &peer, from),
            Decision::Deny(DenyReason::RevokedKey)
        );
        prop_assert_eq!(
            reg.admit("r-key".to_string(), key, peer.clone(), from, 1, None, b"k".to_vec()),
            Err(RevocationError::RevokedKey)
        );

        // Outside [from, until): allowed again; duplicate record_id rejected.
        prop_assert_eq!(reg.admission_decision(&key, &peer, until), Decision::Allow);
        prop_assert_eq!(reg.relay_decision(&key, &peer, until), Decision::Allow);
        prop_assert!(reg
            .admit("r-ok".to_string(), key, peer.clone(), until, 2, None, b"ok".to_vec())
            .is_ok());
        prop_assert_eq!(
            reg.admit("r-ok".to_string(), key, peer, until, 2, None, b"ok".to_vec()),
            Err(RevocationError::DuplicateRecordId("r-ok".to_string()))
        );
    }

    #[test]
    fn prop_sweep_classifies_before_vs_under_and_skips_after_bounded_until(
        key in any::<[u8; 32]>(),
        other_key in any::<[u8; 32]>(),
        from in 100u64..5_000,
        span in 1u64..500,
        before_delta in 1u64..100,
        after_delta in 0u64..100,
        policy_ver in 1u64..100,
        payload in prop::collection::vec(any::<u8>(), 1..=32),
    ) {
        prop_assume!(key != other_key);
        let t_before = from.saturating_sub(before_delta);
        prop_assume!(t_before < from);
        let until = from.saturating_add(span);
        let t_during = from;
        let t_after = until.saturating_add(after_delta);

        let mut reg = RevocationRegistry::new();
        prop_assert!(reg
            .admit("r-before".into(), key, "p1".into(), t_before, policy_ver, Some(999_999), payload.clone())
            .is_ok());
        prop_assert!(reg
            .admit("r-during".into(), key, "p1".into(), t_during, policy_ver, Some(0), payload.clone())
            .is_ok());
        prop_assert!(reg
            .admit("r-after".into(), key, "p1".into(), t_after, policy_ver, None, payload.clone())
            .is_ok());
        prop_assert!(reg
            .admit("r-other".into(), other_key, "p2".into(), t_during, policy_ver, None, payload.clone())
            .is_ok());

        let recorded_at = until.saturating_add(10);
        let affected = reg.apply_revocation(RevocationRecord {
            record_id: "rev-sweep".into(),
            subject: RevocationSubject::Key(key),
            effective_from: from,
            effective_until: Some(until),
            reason: RevocationReason::KeyCompromise,
            recorded_at,
        });
        prop_assert_eq!(affected, Ok(vec!["r-before".to_string(), "r-during".to_string()]));

        if let Some(rec) = reg.find_record("r-before") {
            prop_assert_eq!(
                &rec.status,
                &RecordStatus::Flagged {
                    flagged_at: recorded_at,
                    cause: AffectCause::AdmittedBeforeRevocation,
                }
            );
            prop_assert!(rec.status.is_releasable());
            prop_assert_eq!(rec.status.historical_validity(), HistoricalValidity::Indeterminate);
            prop_assert_eq!(&rec.signed_bytes, &payload);
            prop_assert_eq!(rec.admission_evidence.policy_version, policy_ver);
            prop_assert_eq!(rec.issuer_claimed_at, Some(999_999));
        } else {
            prop_assert!(false, "r-before missing");
        }

        if let Some(rec) = reg.find_record("r-during") {
            prop_assert_eq!(
                &rec.status,
                &RecordStatus::Quarantined {
                    quarantined_at: recorded_at,
                    cause: AffectCause::AdmittedUnderRevocation,
                }
            );
            prop_assert!(!rec.status.is_releasable());
            prop_assert_eq!(rec.status.historical_validity(), HistoricalValidity::Indeterminate);
            prop_assert_eq!(&rec.signed_bytes, &payload);
        } else {
            prop_assert!(false, "r-during missing");
        }

        if let Some(rec) = reg.find_record("r-after") {
            prop_assert_eq!(&rec.status, &RecordStatus::Accepted);
            prop_assert!(rec.status.is_releasable());
            prop_assert_eq!(rec.status.historical_validity(), HistoricalValidity::Valid);
        } else {
            prop_assert!(false, "r-after missing");
        }

        if let Some(rec) = reg.find_record("r-other") {
            prop_assert_eq!(&rec.status, &RecordStatus::Accepted);
        } else {
            prop_assert!(false, "r-other missing");
        }
    }

    #[test]
    fn prop_flagged_escalates_to_quarantined_and_never_deescalates(
        key in any::<[u8; 32]>(),
        t0 in 100u64..5_000,
        d1 in 1u64..100,
        d2 in 1u64..100,
        claimed_at in prop::option::of(any::<u64>()),
    ) {
        let mut reg = RevocationRegistry::new();
        prop_assert!(reg
            .admit("r1".into(), key, "p1".into(), t0, 1, claimed_at, b"data".to_vec())
            .is_ok());

        // Revocation starting after t0 -> Flagged.
        let r1_aff = reg.apply_revocation(RevocationRecord {
            record_id: "rev-1".into(),
            subject: RevocationSubject::Key(key),
            effective_from: t0.saturating_add(d1),
            effective_until: None,
            reason: RevocationReason::KeyCompromise,
            recorded_at: t0.saturating_add(d1),
        });
        prop_assert_eq!(r1_aff, Ok(vec!["r1".to_string()]));
        prop_assert!(matches!(
            reg.find_record("r1").map(|r| &r.status),
            Some(RecordStatus::Flagged { .. })
        ), "assertion failed");

        // Wider revocation covering t0 -> escalates Flagged to Quarantined.
        let r2_aff = reg.apply_revocation(RevocationRecord {
            record_id: "rev-2".into(),
            subject: RevocationSubject::Key(key),
            effective_from: t0,
            effective_until: None,
            reason: RevocationReason::KeyCompromise,
            recorded_at: t0.saturating_add(d1).saturating_add(1),
        });
        prop_assert_eq!(r2_aff, Ok(vec!["r1".to_string()]));
        prop_assert!(matches!(
            reg.find_record("r1").map(|r| &r.status),
            Some(RecordStatus::Quarantined { .. })
        ), "assertion failed");

        // Later revocation after t0 must NOT de-escalate Quarantined back to Flagged.
        let r3_aff = reg.apply_revocation(RevocationRecord {
            record_id: "rev-3".into(),
            subject: RevocationSubject::Key(key),
            effective_from: t0.saturating_add(d1).saturating_add(d2),
            effective_until: None,
            reason: RevocationReason::AdministrativeDisable,
            recorded_at: t0.saturating_add(d1).saturating_add(d2),
        });
        prop_assert_eq!(r3_aff, Ok(Vec::new()));
        prop_assert!(matches!(
            reg.find_record("r1").map(|r| &r.status),
            Some(RecordStatus::Quarantined { .. })
        ), "assertion failed");
    }

    #[test]
    fn prop_witness_revalidation_clears_quarantine_and_enforces_coverage(
        key in any::<[u8; 32]>(),
        admitted_at in 10u64..5_000,
        shortfall in 1u64..10,
        margin in 0u64..500,
        now in 5_000u64..10_000,
    ) {
        let mut reg = RevocationRegistry::new();
        prop_assert!(reg
            .admit("r1".into(), key, "p1".into(), admitted_at, 1, None, b"bytes".to_vec())
            .is_ok());

        // Accepted record is not eligible for revalidation.
        prop_assert_eq!(
            reg.revalidate(
                "r1",
                &RevalidationEvidence::WitnessedGoodThrough { through: admitted_at },
                now,
            ),
            Err(RevocationError::NotEligibleForRevalidation("r1".to_string()))
        );
        prop_assert_eq!(
            reg.revalidate(
                "missing",
                &RevalidationEvidence::WitnessedGoodThrough { through: admitted_at },
                now,
            ),
            Err(RevocationError::UnknownRecord("missing".to_string()))
        );

        prop_assert!(reg
            .apply_revocation(RevocationRecord {
                record_id: "rev-1".into(),
                subject: RevocationSubject::Key(key),
                effective_from: admitted_at,
                effective_until: None,
                reason: RevocationReason::KeyCompromise,
                recorded_at: admitted_at.saturating_add(1),
            })
            .is_ok(), "assertion failed");

        // Insufficient witness fails without clearing quarantine.
        let short_through = admitted_at.saturating_sub(shortfall);
        prop_assert_eq!(
            reg.revalidate(
                "r1",
                &RevalidationEvidence::WitnessedGoodThrough { through: short_through },
                now,
            ),
            Err(RevocationError::InsufficientWitness {
                through: short_through,
                admitted_at,
            })
        );
        prop_assert_eq!(reg.quarantined_count(), 1);

        // Sufficient witness clears quarantine to Revalidated.
        let good_through = admitted_at.saturating_add(margin);
        prop_assert_eq!(
            reg.revalidate(
                "r1",
                &RevalidationEvidence::WitnessedGoodThrough { through: good_through },
                now,
            ),
            Ok(RevalidationMethod::IndependentWitness)
        );
        prop_assert_eq!(reg.quarantined_count(), 0);
        prop_assert_eq!(reg.releasable_count(), 1);
        if let Some(rec) = reg.find_record("r1") {
            prop_assert_eq!(
                &rec.status,
                &RecordStatus::Revalidated {
                    revalidated_at: now,
                    method: RevalidationMethod::IndependentWitness,
                }
            );
            prop_assert_eq!(rec.status.historical_validity(), HistoricalValidity::Valid);
        }

        // Second revalidation rejected.
        prop_assert_eq!(
            reg.revalidate(
                "r1",
                &RevalidationEvidence::WitnessedGoodThrough { through: good_through },
                now,
            ),
            Err(RevocationError::NotEligibleForRevalidation("r1".to_string()))
        );
    }

    #[test]
    fn prop_reattestation_verifies_ed25519_and_rejects_revoked_attesting_key(
        bad_seed in any::<[u8; 32]>(),
        good_seed in any::<[u8; 32]>(),
        revoked_att_seed in any::<[u8; 32]>(),
        payload in prop::collection::vec(any::<u8>(), 1..=64),
        t0 in 100u64..2_000,
    ) {
        let (_, bad_vk) = key_from_seed(bad_seed);
        let (good_sk, good_vk) = key_from_seed(good_seed);
        let (rev_att_sk, rev_att_vk) = key_from_seed(revoked_att_seed);
        prop_assume!(good_vk != bad_vk && good_vk != rev_att_vk && rev_att_vk != bad_vk);

        let mut reg = RevocationRegistry::new();
        prop_assert!(reg
            .admit("r1".into(), bad_vk, "p1".into(), t0, 1, None, payload.clone())
            .is_ok());
        prop_assert!(reg
            .apply_revocation(RevocationRecord {
                record_id: "rev-bad".into(),
                subject: RevocationSubject::Key(bad_vk),
                effective_from: t0,
                effective_until: None,
                reason: RevocationReason::KeyCompromise,
                recorded_at: t0.saturating_add(1),
            })
            .is_ok(), "assertion failed");
        prop_assert!(reg
            .apply_revocation(RevocationRecord {
                record_id: "rev-att".into(),
                subject: RevocationSubject::Key(rev_att_vk),
                effective_from: t0,
                effective_until: None,
                reason: RevocationReason::KeyCompromise,
                recorded_at: t0.saturating_add(1),
            })
            .is_ok(), "assertion failed");

        let now = t0.saturating_add(10);
        // Valid signature under a revoked attesting key -> AttestingKeyRevoked.
        let rev_sig = rev_att_sk.sign(&payload).to_bytes();
        prop_assert_eq!(
            reg.revalidate(
                "r1",
                &RevalidationEvidence::Reattested {
                    key: rev_att_vk,
                    signature: rev_sig,
                },
                now,
            ),
            Err(RevocationError::AttestingKeyRevoked)
        );

        // Tampered signature under a good key -> BadAttestationSignature.
        let mut good_sig = good_sk.sign(&payload).to_bytes();
        good_sig[0] ^= 0xFF;
        prop_assert_eq!(
            reg.revalidate(
                "r1",
                &RevalidationEvidence::Reattested {
                    key: good_vk,
                    signature: good_sig,
                },
                now,
            ),
            Err(RevocationError::BadAttestationSignature)
        );
        prop_assert_eq!(reg.quarantined_count(), 1);

        // Valid signature under unrevoked key -> Revalidated, bytes preserved.
        let valid_sig = good_sk.sign(&payload).to_bytes();
        prop_assert_eq!(
            reg.revalidate(
                "r1",
                &RevalidationEvidence::Reattested {
                    key: good_vk,
                    signature: valid_sig,
                },
                now,
            ),
            Ok(RevalidationMethod::Reattestation)
        );
        prop_assert_eq!(reg.quarantined_count(), 0);
        if let Some(rec) = reg.find_record("r1") {
            prop_assert_eq!(&rec.signed_bytes, &payload);
        }
    }

    #[test]
    fn prop_revalidated_record_stays_immune_to_later_revocations(
        key in any::<[u8; 32]>(),
        t0 in 100u64..2_000,
    ) {
        let mut reg = RevocationRegistry::new();
        prop_assert!(reg
            .admit("r1".into(), key, "peer-a".into(), t0, 1, None, b"immutable".to_vec())
            .is_ok());
        prop_assert!(reg
            .apply_revocation(RevocationRecord {
                record_id: "rev-1".into(),
                subject: RevocationSubject::Key(key),
                effective_from: t0,
                effective_until: None,
                reason: RevocationReason::KeyCompromise,
                recorded_at: t0.saturating_add(1),
            })
            .is_ok(), "assertion failed");
        prop_assert_eq!(
            reg.revalidate(
                "r1",
                &RevalidationEvidence::WitnessedGoodThrough { through: t0 },
                t0.saturating_add(2),
            ),
            Ok(RevalidationMethod::IndependentWitness)
        );

        // Subsequent peer-level revocation covering t0 does not affect Revalidated record.
        let aff = reg.apply_revocation(RevocationRecord {
            record_id: "rev-2".into(),
            subject: RevocationSubject::Peer("peer-a".into()),
            effective_from: 0,
            effective_until: None,
            reason: RevocationReason::PeerCompromise,
            recorded_at: t0.saturating_add(3),
        });
        prop_assert_eq!(aff, Ok(Vec::new()));
        prop_assert!(matches!(
            reg.find_record("r1").map(|r| &r.status),
            Some(RecordStatus::Revalidated { .. })
        ), "assertion failed");
    }

    #[test]
    fn prop_random_registry_trace_summary_accounting(
        ops in prop::collection::vec((0u8..3, 0u8..4, 0u8..4, 1u64..500, 0u64..200), 1..=35),
        query_at in 0u64..700,
    ) {
        let mut reg = RevocationRegistry::new();
        for (i, (op, key_tag, peer_tag, ts, span)) in ops.into_iter().enumerate() {
            let key = [key_tag; 32];
            let peer = format!("peer-{peer_tag}");
            match op {
                0 => {
                    let _ = reg.admit(
                        format!("rec-{i}"),
                        key,
                        peer,
                        ts,
                        1,
                        None,
                        vec![key_tag, peer_tag],
                    );
                }
                1 => {
                    let subject = if i % 2 == 0 {
                        RevocationSubject::Key(key)
                    } else {
                        RevocationSubject::Peer(peer)
                    };
                    let until = if span == 0 {
                        None
                    } else {
                        Some(ts.saturating_add(span))
                    };
                    let _ = reg.apply_revocation(RevocationRecord {
                        record_id: format!("rev-{i}"),
                        subject,
                        effective_from: ts,
                        effective_until: until,
                        reason: RevocationReason::KeyCompromise,
                        recorded_at: ts,
                    });
                }
                _ => {
                    let target_id = format!("rec-{}", i.saturating_sub(1));
                    let _ = reg.revalidate(
                        &target_id,
                        &RevalidationEvidence::WitnessedGoodThrough { through: ts },
                        ts.saturating_add(1),
                    );
                }
            }

            let summary = reg.summary_at(query_at);
            prop_assert_eq!(summary.total_records, reg.records().len());
            prop_assert_eq!(summary.total_revocations, reg.revocations().len());
            prop_assert_eq!(summary.active_revocations, reg.active_revocations_at(query_at));
            prop_assert!(summary.active_revocations <= summary.total_revocations);
            prop_assert_eq!(summary.quarantined_records, reg.quarantined_count());
            prop_assert_eq!(
                summary
                    .accepted_records
                    .saturating_add(summary.flagged_records)
                    .saturating_add(summary.quarantined_records)
                    .saturating_add(summary.revalidated_records),
                summary.total_records
            );
            prop_assert_eq!(
                summary
                    .quarantined_records
                    .saturating_add(reg.releasable_count()),
                summary.total_records
            );
        }
    }
}
