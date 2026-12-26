#![allow(clippy::unwrap_used, clippy::expect_used)]

//! Property-based tests for `id_sync::federation::slices::b02_key_revocation`
//! (Run 74 audit, Refs #4406, Refs #20785).

use id_sync::federation::slices::b02_key_revocation::{
    Decision, DenyReason, RevocationError, RevocationReason, RevocationRecord, RevocationRegistry,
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
    #[test]
    fn revocation_record_covers_half_open_and_unbounded_intervals(
        key in any::<[u8; 32]>(),
        from in 10u64..=10_000,
        span in 1u64..=5_000,
        probe in 0u64..=20_000,
        reason in arb_reason(),
    ) {
        let until = from + span;
        let bounded = RevocationRecord {
            record_id: "rev-bounded".to_owned(),
            subject: RevocationSubject::Key(key),
            effective_from: from,
            effective_until: Some(until),
            reason,
            recorded_at: from,
        };
        prop_assert!(bounded.interval_valid());
        prop_assert_eq!(bounded.covers(probe), probe >= from && probe < until);
        prop_assert!(!bounded.covers(from - 1));
        prop_assert!(bounded.covers(from));
        prop_assert!(!bounded.covers(until));

        let unbounded = RevocationRecord {
            record_id: "rev-unbounded".to_owned(),
            subject: RevocationSubject::Key(key),
            effective_from: from,
            effective_until: None,
            reason,
            recorded_at: from,
        };
        prop_assert!(unbounded.interval_valid());
        prop_assert_eq!(unbounded.covers(probe), probe >= from);
        prop_assert!(!reason.to_string().is_empty());
    }

    #[test]
    fn inverted_interval_is_rejected_without_mutating_registry(
        key in any::<[u8; 32]>(),
        from in 100u64..=10_000,
        back in 0u64..=100,
    ) {
        let until = from - back; // until <= from -> invalid
        let bad = RevocationRecord {
            record_id: "rev-bad".to_owned(),
            subject: RevocationSubject::Key(key),
            effective_from: from,
            effective_until: Some(until),
            reason: RevocationReason::AdministrativeDisable,
            recorded_at: from,
        };
        prop_assert!(!bad.interval_valid());

        let mut reg = RevocationRegistry::new();
        let err = reg.apply_revocation(bad).expect_err("inverted interval must fail");
        prop_assert_eq!(err, RevocationError::InvertedInterval { from, until });
        prop_assert!(reg.revocations().is_empty());
    }

    #[test]
    fn key_and_peer_revocations_gate_admission_and_relay_and_quarantine_retroactively(
        key in any::<[u8; 32]>(),
        other_key in any::<[u8; 32]>(),
        admitted_at in 100u64..=5_000,
        rev_from in 100u64..=5_000,
        span in 10u64..=1_000,
        bytes in prop::collection::vec(any::<u8>(), 1..=64),
    ) {
        prop_assume!(key != other_key);
        // Current B02 contract (`apply_revocation`, b02_key_revocation.rs):
        // the retroactive sweep leaves a record admitted at or after the
        // revocation's exclusive `until` untouched, because it was admitted
        // after the revocation stopped applying. This property exercises
        // the sweep/gating path, so the record must be admitted before
        // `until` (admitted before `rev_from` it is flagged; inside the
        // interval it is quarantined — both are reported as affected).
        prop_assume!(admitted_at < rev_from + span);
        let mut reg = RevocationRegistry::new();

        // Admit a record before any revocation exists.
        reg.admit(
            "rec-1".to_owned(),
            key,
            "peer-a".to_owned(),
            admitted_at,
            1,
            Some(admitted_at),
            bytes.clone(),
        )
        .expect("initial admission succeeds");
        prop_assert_eq!(reg.records().len(), 1);
        prop_assert_eq!(reg.releasable_count(), 1);

        // Duplicate record id is refused.
        let dup_err = reg
            .admit(
                "rec-1".to_owned(),
                other_key,
                "peer-b".to_owned(),
                admitted_at,
                1,
                None,
                bytes,
            )
            .expect_err("duplicate record id");
        prop_assert_eq!(dup_err, RevocationError::DuplicateRecordId("rec-1".to_owned()));

        // Apply bounded key revocation.
        let until = rev_from + span;
        let rev = RevocationRecord {
            record_id: "rev-1".to_owned(),
            subject: RevocationSubject::Key(key),
            effective_from: rev_from,
            effective_until: Some(until),
            reason: RevocationReason::KeyCompromise,
            recorded_at: rev_from,
        };
        let affected = reg.apply_revocation(rev).expect("apply revocation");
        prop_assert_eq!(affected, vec!["rec-1".to_owned()]);

        // Inside [rev_from, until): blocked for both admission and relay.
        prop_assert!(reg.is_key_blocked_at(&key, rev_from));
        prop_assert_eq!(
            reg.admission_decision(&key, "peer-a", rev_from),
            Decision::Deny(DenyReason::RevokedKey)
        );
        prop_assert_eq!(
            reg.relay_decision(&key, "peer-a", rev_from),
            Decision::Deny(DenyReason::RevokedKey)
        );
        prop_assert_eq!(reg.active_revocations_at(rev_from), 1);

        // At and after `until`: suspension expires and key is allowed again.
        prop_assert!(!reg.is_key_blocked_at(&key, until));
        prop_assert_eq!(reg.admission_decision(&key, "peer-a", until), Decision::Allow);
        prop_assert_eq!(reg.active_revocations_at(until), 0);

        // Unrelated key remains unaffected.
        prop_assert!(!reg.is_key_blocked_at(&other_key, rev_from));
        prop_assert_eq!(
            reg.admission_decision(&other_key, "peer-a", rev_from),
            Decision::Allow
        );

        // Summary stays consistent with individual counters.
        let summary = reg.summary_at(rev_from);
        prop_assert_eq!(summary.active_revocations, reg.active_revocations_at(rev_from));
        prop_assert_eq!(summary.quarantined_records, reg.quarantined_count());
        // `RevocationSummary` has no `releasable_records` field on current
        // main: releasable = every status except `Quarantined`, i.e.
        // Accepted + Flagged + Revalidated.
        prop_assert_eq!(
            summary.accepted_records + summary.flagged_records + summary.revalidated_records,
            reg.releasable_count()
        );
    }

    #[test]
    fn peer_disable_denies_new_admission_with_disabled_peer(
        key in any::<[u8; 32]>(),
        from in 100u64..=5_000,
    ) {
        let mut reg = RevocationRegistry::new();
        let rev = RevocationRecord {
            record_id: "rev-peer-1".to_owned(),
            subject: RevocationSubject::Peer("peer-bad".to_owned()),
            effective_from: from,
            effective_until: None,
            reason: RevocationReason::PeerCompromise,
            recorded_at: from,
        };
        reg.apply_revocation(rev).expect("apply peer revocation");

        prop_assert!(reg.is_peer_blocked_at("peer-bad", from));
        prop_assert_eq!(
            reg.admission_decision(&key, "peer-bad", from),
            Decision::Deny(DenyReason::DisabledPeer)
        );
        let err = reg
            .admit(
                "rec-denied".to_owned(),
                key,
                "peer-bad".to_owned(),
                from,
                1,
                None,
                vec![1, 2, 3],
            )
            .expect_err("disabled peer must be denied");
        prop_assert_eq!(err, RevocationError::DisabledPeer);
    }
}
