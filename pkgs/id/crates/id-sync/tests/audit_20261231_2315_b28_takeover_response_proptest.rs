//! Property-based audit tests for `id_sync::federation::slices::b28_takeover_response`.
//!
//! Covers server enrollment and key rotation, `KeyCompromise` vs `ServerTakeover`
//! vs `Undetermined` incident declarations, `BlastRadius` `Prior`/`Suspect`
//! window classification, `HistoricalValidity::Indeterminate` transitions,
//! `Refusal::HostileLineage` for post-takeover keys, `AttestingKeyInHostileLineage`
//! rejection on revalidation, and `IndependentWitness` / `Reattestation` clearance.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeSet;

use ed25519_dalek::{Signer, SigningKey};
use id_sync::federation::slices::b02_key_revocation::{
    HistoricalValidity, RecordStatus, RevalidationEvidence, RevalidationMethod,
};
use id_sync::federation::slices::b28_takeover_response::{
    Cause, Declaration, IncidentKind, ObjectId, Refusal, TakeoverError, TakeoverResponder, Window,
};
use proptest::prelude::*;

fn arb_bytes32() -> impl Strategy<Value = [u8; 32]> {
    prop::array::uniform32(any::<u8>())
}

fn key_from_seed(seed: [u8; 32]) -> SigningKey {
    SigningKey::from_bytes(&seed)
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    /// `KeyCompromise` revokes only the named leaked keys, keeps the server
    /// enabled, classifies admitted records strictly by local `admitted_at`
    /// vs `suspected_from` (ignoring `issuer_claimed_at`), and allows a fresh
    /// rotated key of the same honest server to re-attest prior/suspect records.
    #[test]
    fn key_compromise_isolates_leaked_key_and_allows_honest_reattestation(
        k1_seed in arb_bytes32(),
        k2_seed in arb_bytes32(),
        obj_prior in arb_bytes32(),
        obj_suspect in arb_bytes32(),
        payload_prior in prop::collection::vec(any::<u8>(), 1..=32),
        payload_suspect in prop::collection::vec(any::<u8>(), 1..=32),
        enroll_at in 10u64..=1_000,
        prior_delta in 1u64..=50,
        suspect_gap in 1u64..=50,
        detect_gap in 0u64..=50,
        backdated_claim in 0u64..=10,
    ) {
        let sk1 = key_from_seed(k1_seed);
        let sk2 = key_from_seed(k2_seed);
        let pk1 = sk1.verifying_key().to_bytes();
        let pk2 = sk2.verifying_key().to_bytes();
        prop_assume!(pk1 != pk2);

        let mut resp = TakeoverResponder::new();
        resp.enroll_server("srv-honest", pk1, enroll_at).unwrap();
        prop_assert_eq!(
            resp.enroll_server("srv-honest", pk1, enroll_at),
            Err(TakeoverError::DuplicateServer("srv-honest".to_owned()))
        );

        let prior_at = enroll_at + prior_delta;
        let suspected_from = prior_at + suspect_gap;
        let suspect_at = suspected_from;
        let detect_at = suspected_from + detect_gap;

        resp.rotate("srv-honest", pk2, prior_at, 100).unwrap();

        // Admit one prior record and one suspect record (with backdated issuer_claimed_at).
        resp.admit(
            "rec-prior",
            obj_prior,
            pk1,
            "srv-honest",
            prior_at,
            Some(backdated_claim),
            payload_prior,
        )
        .unwrap();
        resp.admit(
            "rec-suspect",
            obj_suspect,
            pk1,
            "srv-honest",
            suspect_at,
            Some(backdated_claim),
            payload_suspect.clone(),
        )
        .unwrap();

        let mut leaked = BTreeSet::new();
        leaked.insert(pk1);
        let blast = resp
            .declare(
                Declaration {
                    incident_id: "inc-kc".to_owned(),
                    server: "srv-honest".to_owned(),
                    kind: IncidentKind::KeyCompromise { keys: leaked },
                    suspected_from,
                },
                detect_at,
            )
            .unwrap();

        prop_assert_eq!(blast.cause, Cause::KeyCompromise);
        prop_assert!(!blast.cause.server_hostile());
        prop_assert_eq!(blast.record_count(), 2);
        prop_assert_eq!(blast.count_in_window(Window::Prior), 1);
        prop_assert_eq!(blast.count_in_window(Window::Suspect), 1);
        prop_assert!(blast.in_window(Window::Prior).contains("rec-prior"));
        prop_assert!(blast.in_window(Window::Suspect).contains("rec-suspect"));
        prop_assert!(blast.objects.contains(&obj_prior));
        prop_assert!(blast.objects.contains(&obj_suspect));

        // Prior is Flagged, Suspect is Quarantined; both are historically Indeterminate.
        let prior_is_flagged = matches!(
            blast.records["rec-prior"].status,
            RecordStatus::Flagged { .. }
        );
        prop_assert!(prior_is_flagged);
        let suspect_is_quarantined = matches!(
            blast.records["rec-suspect"].status,
            RecordStatus::Quarantined { .. }
        );
        prop_assert!(suspect_is_quarantined);
        prop_assert_eq!(
            resp.historical_validity("rec-prior"),
            Some(HistoricalValidity::Indeterminate)
        );
        prop_assert_eq!(
            resp.historical_validity("rec-suspect"),
            Some(HistoricalValidity::Indeterminate)
        );

        // Leaked key pk1 is refused; unrevoked rotated key pk2 is still allowed.
        prop_assert_eq!(
            resp.decision(&pk1, "srv-honest", detect_at),
            Err(Refusal::RevokedKey)
        );
        prop_assert_eq!(resp.decision(&pk2, "srv-honest", detect_at), Ok(()));

        // Honest server's rotated key pk2 may re-attest rec-suspect.
        let sig = sk2.sign(&payload_suspect).to_bytes();
        let method = resp
            .revalidate(
                "rec-suspect",
                &RevalidationEvidence::Reattested {
                    key: pk2,
                    signature: sig,
                },
                detect_at + 1,
            )
            .unwrap();
        prop_assert_eq!(method, RevalidationMethod::Reattestation);
        prop_assert_eq!(
            resp.historical_validity("rec-suspect"),
            Some(HistoricalValidity::Valid)
        );

        // Independent witness covering prior_at clears rec-prior.
        let witness_method = resp
            .revalidate(
                "rec-prior",
                &RevalidationEvidence::WitnessedGoodThrough { through: prior_at },
                detect_at + 1,
            )
            .unwrap();
        prop_assert_eq!(witness_method, RevalidationMethod::IndependentWitness);
        prop_assert_eq!(
            resp.historical_validity("rec-prior"),
            Some(HistoricalValidity::Valid)
        );
    }

    /// `ServerTakeover` and `Undetermined` both disable the server, revoke all
    /// lineage keys, refuse even newly rotated keys as `HostileLineage` (when
    /// supplied by another peer), and block re-attestation by any key of the
    /// hostile server's lineage.
    #[test]
    fn takeover_and_undetermined_block_hostile_lineage_and_reattestation(
        k1_seed in arb_bytes32(),
        k2_seed in arb_bytes32(),
        ext_seed in arb_bytes32(),
        obj_id in arb_bytes32(),
        payload in prop::collection::vec(any::<u8>(), 1..=32),
        undetermined in any::<bool>(),
        enroll_at in 10u64..=1_000,
    ) {
        let sk1 = key_from_seed(k1_seed);
        let sk2 = key_from_seed(k2_seed);
        let sk_ext = key_from_seed(ext_seed);
        let pk1 = sk1.verifying_key().to_bytes();
        let pk2 = sk2.verifying_key().to_bytes();
        let pk_ext = sk_ext.verifying_key().to_bytes();
        prop_assume!(pk1 != pk2 && pk1 != pk_ext && pk2 != pk_ext);

        let mut resp = TakeoverResponder::new();
        resp.enroll_server("srv-bad", pk1, enroll_at).unwrap();
        resp.admit("rec-1", obj_id, pk1, "srv-bad", enroll_at + 5, None, payload.clone())
            .unwrap();

        let kind = if undetermined {
            IncidentKind::Undetermined
        } else {
            IncidentKind::ServerTakeover
        };
        let blast = resp
            .declare(
                Declaration {
                    incident_id: "inc-hostile".to_owned(),
                    server: "srv-bad".to_owned(),
                    kind,
                    suspected_from: enroll_at + 5,
                },
                enroll_at + 10,
            )
            .unwrap();

        let expected_cause = if undetermined {
            Cause::Indeterminate
        } else {
            Cause::ServerTakeover
        };
        prop_assert_eq!(blast.cause, expected_cause);
        prop_assert!(blast.cause.server_hostile());
        prop_assert_eq!(resp.hostile_incident_count(), 1);
        prop_assert!(resp.incident("inc-hostile").unwrap().peer_disabled);

        // Rotate a post-takeover key pk2 into srv-bad's lineage.
        resp.rotate("srv-bad", pk2, enroll_at + 15, 50).unwrap();

        // Data from srv-bad is refused as DisabledPeer; pk2 via another relay is refused as HostileLineage.
        prop_assert_eq!(
            resp.decision(&pk2, "srv-bad", enroll_at + 20),
            Err(Refusal::DisabledPeer)
        );
        prop_assert_eq!(
            resp.decision(&pk2, "relay-other", enroll_at + 20),
            Err(Refusal::HostileLineage)
        );

        // Re-attestation by hostile server's post-takeover key pk2 is rejected.
        let bad_sig = sk2.sign(&payload).to_bytes();
        prop_assert_eq!(
            resp.revalidate(
                "rec-1",
                &RevalidationEvidence::Reattested {
                    key: pk2,
                    signature: bad_sig,
                },
                enroll_at + 25,
            ),
            Err(TakeoverError::AttestingKeyInHostileLineage)
        );

        // External unrevoked key can still re-attest.
        let ext_sig = sk_ext.sign(&payload).to_bytes();
        prop_assert_eq!(
            resp.revalidate(
                "rec-1",
                &RevalidationEvidence::Reattested {
                    key: pk_ext,
                    signature: ext_sig,
                },
                enroll_at + 26,
            ),
            Ok(RevalidationMethod::Reattestation)
        );
    }

    /// Declaration validation rejects unknown servers, empty key sets, keys
    /// outside lineage, `suspected_from > now`, and duplicate incident IDs.
    #[test]
    fn declare_rejects_invalid_declarations(
        k1_seed in arb_bytes32(),
        stranger_seed in arb_bytes32(),
        now in 50u64..=10_000,
        future_gap in 1u64..=500,
    ) {
        let pk1 = key_from_seed(k1_seed).verifying_key().to_bytes();
        let pk_stranger = key_from_seed(stranger_seed).verifying_key().to_bytes();
        prop_assume!(pk1 != pk_stranger);

        let mut resp = TakeoverResponder::new();
        resp.enroll_server("srv-1", pk1, 10).unwrap();

        prop_assert_eq!(
            resp.declare(
                Declaration {
                    incident_id: "i1".to_owned(),
                    server: "missing".to_owned(),
                    kind: IncidentKind::ServerTakeover,
                    suspected_from: now,
                },
                now,
            ),
            Err(TakeoverError::UnknownServer("missing".to_owned()))
        );

        prop_assert_eq!(
            resp.declare(
                Declaration {
                    incident_id: "i2".to_owned(),
                    server: "srv-1".to_owned(),
                    kind: IncidentKind::ServerTakeover,
                    suspected_from: now + future_gap,
                },
                now,
            ),
            Err(TakeoverError::SuspicionAfterDetection)
        );

        prop_assert_eq!(
            resp.declare(
                Declaration {
                    incident_id: "i3".to_owned(),
                    server: "srv-1".to_owned(),
                    kind: IncidentKind::KeyCompromise { keys: BTreeSet::new() },
                    suspected_from: now,
                },
                now,
            ),
            Err(TakeoverError::NoKeys)
        );

        let mut foreign = BTreeSet::new();
        foreign.insert(pk_stranger);
        prop_assert_eq!(
            resp.declare(
                Declaration {
                    incident_id: "i4".to_owned(),
                    server: "srv-1".to_owned(),
                    kind: IncidentKind::KeyCompromise { keys: foreign },
                    suspected_from: now,
                },
                now,
            ),
            Err(TakeoverError::KeyNotInLineage(pk_stranger))
        );

        let mut valid_keys = BTreeSet::new();
        valid_keys.insert(pk1);
        resp.declare(
            Declaration {
                incident_id: "i5".to_owned(),
                server: "srv-1".to_owned(),
                kind: IncidentKind::KeyCompromise { keys: valid_keys.clone() },
                suspected_from: now,
            },
            now,
        )
        .unwrap();
        prop_assert_eq!(
            resp.declare(
                Declaration {
                    incident_id: "i5".to_owned(),
                    server: "srv-1".to_owned(),
                    kind: IncidentKind::KeyCompromise { keys: valid_keys },
                    suspected_from: now,
                },
                now,
            ),
            Err(TakeoverError::DuplicateIncident("i5".to_owned()))
        );
    }
}

#[test]
fn blast_radius_returns_none_for_unknown_incident() {
    let resp = TakeoverResponder::new();
    let _: ObjectId = [0u8; 32];
    assert!(resp.blast_radius("does-not-exist").is_none());
    assert!(resp.historical_validity("no-record").is_none());
    assert!(resp.lineage("no-server").is_none());
}
