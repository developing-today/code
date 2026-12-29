#![allow(clippy::unwrap_used, clippy::expect_used)]

//! Property-based audit suite for `id_sync::federation::slices::b02_key_revocation` (#10204).

use ed25519_dalek::{Signer, SigningKey};
use id_sync::federation::slices::b02_key_revocation::{
    Decision, DenyReason, HistoricalValidity, RecordStatus, RevalidationEvidence,
    RevalidationMethod, RevocationError, RevocationReason, RevocationRecord, RevocationRegistry,
    RevocationSubject,
};
use proptest::prelude::*;

fn peer_strategy() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9_-]{1,12}"
}

proptest! {
    #[test]
    fn revocation_interval_half_open_and_rejects_inverted_or_duplicate(
        key in any::<[u8; 32]>(),
        from in 1u64..10_000,
        span in 1u64..1_000,
        bad_delta in 0u64..500,
    ) {
        let until = from + span;
        let rec = RevocationRecord {
            record_id: "rev-1".to_owned(),
            subject: RevocationSubject::Key(key),
            effective_from: from,
            effective_until: Some(until),
            reason: RevocationReason::AdministrativeDisable,
            recorded_at: from,
        };
        prop_assert!(rec.interval_valid());
        prop_assert!(!rec.covers(from - 1));
        prop_assert!(rec.covers(from));
        prop_assert!(rec.covers(until - 1));
        prop_assert!(!rec.covers(until));

        let inverted = RevocationRecord {
            record_id: "rev-bad".to_owned(),
            subject: RevocationSubject::Key(key),
            effective_from: from,
            effective_until: Some(from.saturating_sub(bad_delta)),
            reason: RevocationReason::KeyCompromise,
            recorded_at: from,
        };
        prop_assert!(!inverted.interval_valid());

        let mut reg = RevocationRegistry::new();
        prop_assert!(matches!(
            reg.apply_revocation(inverted),
            Err(RevocationError::InvertedInterval { .. })
        ), "expected InvertedInterval");
        prop_assert_eq!(reg.apply_revocation(rec.clone()), Ok(Vec::new()));
        prop_assert_eq!(
            reg.apply_revocation(rec),
            Err(RevocationError::DuplicateRevocationId("rev-1".to_owned()))
        );
    }

    #[test]
    fn admission_and_relay_decisions_match_and_key_precedes_peer(
        key in any::<[u8; 32]>(),
        peer in peer_strategy(),
        from in 10u64..5_000,
        at_offset in 0u64..500,
    ) {
        let at = from + at_offset;
        let mut reg = RevocationRegistry::new();
        prop_assert_eq!(reg.admission_decision(&key, &peer, at), Decision::Allow);
        prop_assert_eq!(reg.relay_decision(&key, &peer, at), Decision::Allow);

        reg.apply_revocation(RevocationRecord {
            record_id: "rev-peer".to_owned(),
            subject: RevocationSubject::Peer(peer.clone()),
            effective_from: from,
            effective_until: None,
            reason: RevocationReason::PeerCompromise,
            recorded_at: from,
        })
        .unwrap();

        prop_assert_eq!(
            reg.admission_decision(&key, &peer, at),
            Decision::Deny(DenyReason::DisabledPeer)
        );
        prop_assert_eq!(
            reg.relay_decision(&key, &peer, at),
            Decision::Deny(DenyReason::DisabledPeer)
        );
        prop_assert_eq!(
            reg.admit("r-peer".to_owned(), key, peer.clone(), at, 1, None, b"x".to_vec()),
            Err(RevocationError::DisabledPeer)
        );
        prop_assert!(reg.records().is_empty());

        reg.apply_revocation(RevocationRecord {
            record_id: "rev-key".to_owned(),
            subject: RevocationSubject::Key(key),
            effective_from: from,
            effective_until: None,
            reason: RevocationReason::KeyCompromise,
            recorded_at: from,
        })
        .unwrap();

        prop_assert_eq!(
            reg.admission_decision(&key, &peer, at),
            Decision::Deny(DenyReason::RevokedKey)
        );
        prop_assert_eq!(
            reg.relay_decision(&key, &peer, at),
            Decision::Deny(DenyReason::RevokedKey)
        );
        prop_assert_eq!(
            reg.admit("r-key".to_owned(), key, peer, at, 1, None, b"x".to_vec()),
            Err(RevocationError::RevokedKey)
        );
        prop_assert!(reg.records().is_empty());
    }

    #[test]
    fn revocation_sweep_flags_quarantines_escalates_and_preserves_bytes(
        key in any::<[u8; 32]>(),
        peer in peer_strategy(),
        t_early in 10u64..1_000,
        gap in 1u64..500,
        bytes in proptest::collection::vec(any::<u8>(), 1..64),
    ) {
        let t_late = t_early + gap;
        let mut reg = RevocationRegistry::new();
        reg.admit("rec-early".to_owned(), key, peer.clone(), t_early, 7, Some(1), bytes.clone())
            .unwrap();
        reg.admit("rec-late".to_owned(), key, peer, t_late, 7, Some(2), bytes.clone())
            .unwrap();

        let affected = reg
            .apply_revocation(RevocationRecord {
                record_id: "rev-late".to_owned(),
                subject: RevocationSubject::Key(key),
                effective_from: t_late,
                effective_until: None,
                reason: RevocationReason::KeyCompromise,
                recorded_at: t_late + 5,
            })
            .unwrap();
        prop_assert_eq!(affected, vec!["rec-early".to_owned(), "rec-late".to_owned()]);

        let early = reg.find_record("rec-early").unwrap();
        prop_assert!(matches!(early.status, RecordStatus::Flagged { .. }), "expected Flagged status");
        prop_assert!(early.status.is_releasable());
        prop_assert_eq!(early.status.historical_validity(), HistoricalValidity::Indeterminate);
        prop_assert_eq!(&early.signed_bytes, &bytes);

        let late = reg.find_record("rec-late").unwrap();
        prop_assert!(matches!(late.status, RecordStatus::Quarantined { .. }), "expected Quarantined status");
        prop_assert!(!late.status.is_releasable());
        prop_assert_eq!(late.status.historical_validity(), HistoricalValidity::Indeterminate);
        prop_assert_eq!(&late.signed_bytes, &bytes);

        let escalated = reg
            .apply_revocation(RevocationRecord {
                record_id: "rev-early".to_owned(),
                subject: RevocationSubject::Key(key),
                effective_from: t_early,
                effective_until: None,
                reason: RevocationReason::KeyCompromise,
                recorded_at: t_late + 10,
            })
            .unwrap();
        prop_assert_eq!(escalated, vec!["rec-early".to_owned()]);
        prop_assert_eq!(reg.quarantined_count(), 2);
        prop_assert_eq!(reg.releasable_count(), 0);
    }

    #[test]
    fn revalidation_witness_and_reattestation_invariants(
        seed_revoked in any::<[u8; 32]>(),
        seed_attest in any::<[u8; 32]>(),
        peer in peer_strategy(),
        admitted_at in 10u64..5_000,
        bytes in proptest::collection::vec(any::<u8>(), 1..64),
    ) {
        prop_assume!(seed_revoked != seed_attest);

        let sk_revoked = SigningKey::from_bytes(&seed_revoked);
        let vk_revoked = sk_revoked.verifying_key().to_bytes();
        let sk_attest = SigningKey::from_bytes(&seed_attest);
        let vk_attest = sk_attest.verifying_key().to_bytes();

        let mut reg = RevocationRegistry::new();
        reg.admit("r1".to_owned(), vk_revoked, peer.clone(), admitted_at, 1, None, bytes.clone())
            .unwrap();
        reg.admit("r2".to_owned(), vk_revoked, peer, admitted_at, 1, None, bytes.clone())
            .unwrap();

        prop_assert_eq!(
            reg.revalidate(
                "r1",
                &RevalidationEvidence::WitnessedGoodThrough { through: admitted_at },
                admitted_at + 1,
            ),
            Err(RevocationError::NotEligibleForRevalidation("r1".to_owned()))
        );

        reg.apply_revocation(RevocationRecord {
            record_id: "rev-1".to_owned(),
            subject: RevocationSubject::Key(vk_revoked),
            effective_from: admitted_at,
            effective_until: None,
            reason: RevocationReason::KeyCompromise,
            recorded_at: admitted_at + 1,
        })
        .unwrap();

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

        prop_assert_eq!(
            reg.revalidate(
                "r1",
                &RevalidationEvidence::WitnessedGoodThrough {
                    through: admitted_at,
                },
                admitted_at + 2,
            ),
            Ok(RevalidationMethod::IndependentWitness)
        );
        prop_assert_eq!(
            reg.find_record("r1").unwrap().status.historical_validity(),
            HistoricalValidity::Valid
        );

        let revoked_sig = sk_revoked.sign(&bytes).to_bytes();
        prop_assert_eq!(
            reg.revalidate(
                "r2",
                &RevalidationEvidence::Reattested {
                    key: vk_revoked,
                    signature: revoked_sig,
                },
                admitted_at + 3,
            ),
            Err(RevocationError::AttestingKeyRevoked)
        );

        let good_sig = sk_attest.sign(&bytes).to_bytes();
        let mut bad_sig = good_sig;
        bad_sig[0] ^= 0x01;
        prop_assert_eq!(
            reg.revalidate(
                "r2",
                &RevalidationEvidence::Reattested {
                    key: vk_attest,
                    signature: bad_sig,
                },
                admitted_at + 3,
            ),
            Err(RevocationError::BadAttestationSignature)
        );

        prop_assert_eq!(
            reg.revalidate(
                "r2",
                &RevalidationEvidence::Reattested {
                    key: vk_attest,
                    signature: good_sig,
                },
                admitted_at + 3,
            ),
            Ok(RevalidationMethod::Reattestation)
        );
        prop_assert_eq!(reg.quarantined_count(), 0);
        prop_assert_eq!(reg.releasable_count(), 2);
    }
}
