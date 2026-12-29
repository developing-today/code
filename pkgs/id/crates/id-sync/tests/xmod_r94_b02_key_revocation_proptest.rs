//! Property-based tests for `id_sync::federation::slices::b02_key_revocation`
//! (`RevocationRecord` half-open interval coverage, `RevocationRegistry`
//! admission/relay parity, retroactive sweep flagging and quarantine
//! escalation monotonicity, and immutable bytes/evidence preservation).

use id_sync::federation::slices::b02_key_revocation::{
    AffectCause, Decision, DenyReason, HistoricalValidity, RecordStatus, RevocationReason,
    RevocationRecord, RevocationRegistry, RevocationSubject,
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
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn revocation_record_bounded_interval_is_half_open_and_rejects_inverted(
        from in 1_u64..=1_000_000_u64,
        span in 1_u64..=100_000_u64,
        probe in 0_u64..=1_200_000_u64,
        reason in arb_reason(),
    ) {
        let until = from.saturating_add(span);
        let rec = RevocationRecord {
            record_id: String::from("rev-1"),
            subject: RevocationSubject::Key([1_u8; 32]),
            effective_from: from,
            effective_until: Some(until),
            reason,
            recorded_at: from,
        };
        prop_assert!(rec.interval_valid());
        prop_assert_eq!(rec.covers(probe), probe >= from && probe < until);
        prop_assert!(rec.covers(from));
        prop_assert!(!rec.covers(until));

        // Inverted or empty interval is invalid and rejected by apply_revocation.
        let inverted = RevocationRecord {
            record_id: String::from("rev-bad"),
            subject: RevocationSubject::Key([1_u8; 32]),
            effective_from: until,
            effective_until: Some(from),
            reason,
            recorded_at: until,
        };
        prop_assert!(!inverted.interval_valid());
        let mut reg = RevocationRegistry::new();
        prop_assert!(reg.apply_revocation(inverted).is_err());
    }

    #[test]
    fn admission_and_relay_decisions_match_identically_for_key_and_peer_revocations(
        key in any::<[u8; 32]>(),
        other_key in any::<[u8; 32]>(),
        peer in "[a-z0-9_-]{3,12}",
        from in 10_u64..=10_000_u64,
        span in 1_u64..=5_000_u64,
        at in 0_u64..=20_000_u64,
        reason in arb_reason(),
    ) {
        prop_assume!(key != other_key);
        let until = from.saturating_add(span);

        let mut reg = RevocationRegistry::new();
        let res = reg.apply_revocation(RevocationRecord {
            record_id: String::from("rev-key"),
            subject: RevocationSubject::Key(key),
            effective_from: from,
            effective_until: Some(until),
            reason,
            recorded_at: from,
        });
        prop_assert!(res.is_ok());

        let adm = reg.admission_decision(&key, &peer, at);
        let rel = reg.relay_decision(&key, &peer, at);
        prop_assert_eq!(adm, rel);

        if at >= from && at < until {
            prop_assert_eq!(adm, Decision::Deny(DenyReason::RevokedKey));
            prop_assert!(reg.is_key_blocked_at(&key, at));
        } else {
            prop_assert_eq!(adm, Decision::Allow);
            prop_assert!(!reg.is_key_blocked_at(&key, at));
        }

        // Unrelated key remains unaffected.
        prop_assert_eq!(reg.admission_decision(&other_key, &peer, at), Decision::Allow);
        prop_assert_eq!(reg.relay_decision(&other_key, &peer, at), Decision::Allow);
    }

    #[test]
    fn retroactive_sweep_escalates_flagged_to_quarantined_and_preserves_bytes_and_evidence(
        key in any::<[u8; 32]>(),
        peer in "[a-z0-9_-]{3,12}",
        admitted_at in 50_u64..=5_000_u64,
        delta_later in 1_u64..=500_u64,
        delta_earlier in 0_u64..=40_u64,
        policy_version in 1_u64..=100_u64,
        payload in prop::collection::vec(any::<u8>(), 1..=64),
    ) {
        let mut reg = RevocationRegistry::new();
        let admitted = reg.admit(
            String::from("rec-1"),
            key,
            peer,
            admitted_at,
            policy_version,
            Some(admitted_at.saturating_sub(10)),
            payload.clone(),
        );
        prop_assert!(admitted.is_ok());
        prop_assert_eq!(reg.quarantined_count(), 0);
        prop_assert_eq!(reg.releasable_count(), 1);

        // First revocation starts strictly after admission -> record becomes Flagged.
        let later_from = admitted_at.saturating_add(delta_later);
        let sweep1 = reg.apply_revocation(RevocationRecord {
            record_id: String::from("rev-later"),
            subject: RevocationSubject::Key(key),
            effective_from: later_from,
            effective_until: None,
            reason: RevocationReason::KeyCompromise,
            recorded_at: later_from,
        });
        prop_assert!(sweep1.is_ok());
        if let Some(rec) = reg.find_record("rec-1") {
            prop_assert!(matches!(
                rec.status,
                RecordStatus::Flagged {
                    cause: AffectCause::AdmittedBeforeRevocation,
                    ..
                }
            ), "expected Flagged/AdmittedBeforeRevocation after late revocation");
            prop_assert!(rec.status.is_releasable());
            prop_assert_eq!(rec.status.historical_validity(), HistoricalValidity::Indeterminate);
            prop_assert_eq!(&rec.signed_bytes, &payload);
            prop_assert_eq!(rec.admission_evidence.policy_version, policy_version);
            prop_assert_eq!(rec.admission_evidence.revocations_seen, 0);
        } else {
            prop_assert!(false, "record rec-1 missing after first sweep");
        }

        // Second revocation starts at or before admission -> escalates Flagged to Quarantined.
        let earlier_from = admitted_at.saturating_sub(delta_earlier);
        let sweep2 = reg.apply_revocation(RevocationRecord {
            record_id: String::from("rev-earlier"),
            subject: RevocationSubject::Key(key),
            effective_from: earlier_from,
            effective_until: None,
            reason: RevocationReason::KeyCompromise,
            recorded_at: later_from.saturating_add(1),
        });
        prop_assert!(sweep2.is_ok());
        prop_assert_eq!(reg.quarantined_count(), 1);
        prop_assert_eq!(reg.releasable_count(), 0);
        if let Some(rec) = reg.find_record("rec-1") {
            prop_assert!(matches!(
                rec.status,
                RecordStatus::Quarantined {
                    cause: AffectCause::AdmittedUnderRevocation,
                    ..
                }
            ), "expected Quarantined/AdmittedUnderRevocation after retroactive revocation");
            prop_assert!(!rec.status.is_releasable());
            prop_assert_eq!(rec.status.historical_validity(), HistoricalValidity::Indeterminate);
            prop_assert_eq!(&rec.signed_bytes, &payload);
            prop_assert_eq!(rec.admission_evidence.policy_version, policy_version);
            prop_assert_eq!(rec.admission_evidence.revocations_seen, 0);
        } else {
            prop_assert!(false, "record rec-1 missing after second sweep");
        }
    }
}
