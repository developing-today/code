#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::missing_panics_doc,
    missing_docs
)]
//! Property-based tests for `id_sync::federation::slices::b28_takeover_response`.
//!
//! Covers server enrollment and duplicate rejection, declaration validation error
//! paths, `KeyCompromise` vs `ServerTakeover` vs `Undetermined` revocation scopes,
//! blast-radius window partitioning (`Prior` vs `Suspect`) independent of backdated
//! issuer timestamps, late-rotated hostile lineage blocking, and revalidation rules.
//!
//! Refs #10232.

use std::collections::BTreeSet;

use ed25519_dalek::{Signer as _, SigningKey};
use id_sync::federation::slices::b02_key_revocation::{
    HistoricalValidity, RecordStatus, RevalidationEvidence, RevalidationMethod,
};
use id_sync::federation::slices::b28_takeover_response::{
    Cause, Declaration, IncidentKind, Refusal, TakeoverError, TakeoverResponder, Window,
};
use proptest::prelude::*;

fn key_from_seed(seed: [u8; 32]) -> (SigningKey, [u8; 32]) {
    let sk = SigningKey::from_bytes(&seed);
    let vk = sk.verifying_key().to_bytes();
    (sk, vk)
}

proptest! {
    #[test]
    fn enroll_server_tracks_lineage_and_rejects_duplicates(
        srv_a in "[a-z0-9_-]{2,16}",
        srv_b in "[a-z0-9_-]{2,16}",
        key_a in any::<[u8; 32]>(),
        key_b in any::<[u8; 32]>(),
        at_a in 0_u64..10_000_u64,
        at_b in 0_u64..10_000_u64,
    ) {
        prop_assume!(srv_a != srv_b);
        let mut resp = TakeoverResponder::new();
        prop_assert_eq!(resp.server_count(), 0);
        prop_assert!(!resp.is_server_enrolled(&srv_a));

        resp.enroll_server(&srv_a, key_a, at_a)
            .map_err(|err| TestCaseError::fail(format!("enroll srv_a failed: {err:?}")))?;
        prop_assert_eq!(resp.server_count(), 1);
        prop_assert!(resp.is_server_enrolled(&srv_a));
        prop_assert!(resp.lineage(&srv_a).is_some());

        let dup = resp.enroll_server(&srv_a, key_b, at_b);
        prop_assert_eq!(dup, Err(TakeoverError::DuplicateServer(srv_a.clone())));
        prop_assert_eq!(resp.server_count(), 1);

        resp.enroll_server(&srv_b, key_b, at_b)
            .map_err(|err| TestCaseError::fail(format!("enroll srv_b failed: {err:?}")))?;
        prop_assert_eq!(resp.server_count(), 2);
        prop_assert!(resp.is_server_enrolled(&srv_b));
    }

    #[test]
    fn declare_validation_errors_preserve_responder_state(
        server in "[a-z0-9_-]{2,12}",
        unknown_server in "[a-z0-9_-]{2,12}",
        enrolled_key in any::<[u8; 32]>(),
        foreign_key in any::<[u8; 32]>(),
        now in 10_u64..50_000_u64,
        future_delta in 1_u64..5_000_u64,
    ) {
        prop_assume!(server != unknown_server);
        prop_assume!(enrolled_key != foreign_key);

        let mut resp = TakeoverResponder::new();
        resp.enroll_server(&server, enrolled_key, 0)
            .map_err(|err| TestCaseError::fail(format!("enroll failed: {err:?}")))?;

        let err_unknown = resp.declare(
            Declaration {
                incident_id: "inc-unknown".to_owned(),
                server: unknown_server.clone(),
                kind: IncidentKind::ServerTakeover,
                suspected_from: now,
            },
            now,
        );
        prop_assert_eq!(err_unknown, Err(TakeoverError::UnknownServer(unknown_server)));

        let err_future = resp.declare(
            Declaration {
                incident_id: "inc-future".to_owned(),
                server: server.clone(),
                kind: IncidentKind::ServerTakeover,
                suspected_from: now.saturating_add(future_delta),
            },
            now,
        );
        prop_assert_eq!(err_future, Err(TakeoverError::SuspicionAfterDetection));

        let err_nokeys = resp.declare(
            Declaration {
                incident_id: "inc-empty".to_owned(),
                server: server.clone(),
                kind: IncidentKind::KeyCompromise {
                    keys: BTreeSet::new(),
                },
                suspected_from: now,
            },
            now,
        );
        prop_assert_eq!(err_nokeys, Err(TakeoverError::NoKeys));

        let mut bad_keys = BTreeSet::new();
        bad_keys.insert(foreign_key);
        let err_foreign = resp.declare(
            Declaration {
                incident_id: "inc-foreign".to_owned(),
                server,
                kind: IncidentKind::KeyCompromise { keys: bad_keys },
                suspected_from: now,
            },
            now,
        );
        prop_assert_eq!(err_foreign, Err(TakeoverError::KeyNotInLineage(foreign_key)));

        prop_assert_eq!(resp.incident_count(), 0);
        prop_assert_eq!(resp.hostile_incident_count(), 0);
    }

    #[test]
    fn key_compromise_revokes_only_named_key_and_partitions_blast_radius(
        k1 in any::<[u8; 32]>(),
        k2 in any::<[u8; 32]>(),
        obj_prior in any::<[u8; 32]>(),
        obj_suspect in any::<[u8; 32]>(),
        obj_clean in any::<[u8; 32]>(),
        suspected_from in 20_u64..10_000_u64,
        prior_offset in 1_u64..20_u64,
        suspect_offset in 0_u64..500_u64,
        claimed_backdate in 0_u64..10_000_u64,
    ) {
        prop_assume!(k1 != k2);
        let prior_at = suspected_from - prior_offset;
        let suspect_at = suspected_from.saturating_add(suspect_offset);
        let now = suspect_at.saturating_add(10);

        let mut resp = TakeoverResponder::new();
        resp.enroll_server("srv-honest", k1, 0)
            .map_err(|err| TestCaseError::fail(format!("enroll failed: {err:?}")))?;
        resp.rotate("srv-honest", k2, 5, 10)
            .map_err(|err| TestCaseError::fail(format!("rotate failed: {err:?}")))?;

        resp.admit(
            "rec-prior",
            obj_prior,
            k1,
            "srv-honest",
            prior_at,
            Some(claimed_backdate),
            b"p1".to_vec(),
        )
        .map_err(|err| TestCaseError::fail(format!("admit prior failed: {err:?}")))?;
        resp.admit(
            "rec-suspect",
            obj_suspect,
            k1,
            "srv-honest",
            suspect_at,
            Some(0),
            b"p2".to_vec(),
        )
        .map_err(|err| TestCaseError::fail(format!("admit suspect failed: {err:?}")))?;
        resp.admit("rec-clean", obj_clean, k2, "srv-honest", suspect_at, None, b"p3".to_vec())
            .map_err(|err| TestCaseError::fail(format!("admit clean failed: {err:?}")))?;

        let mut leaked = BTreeSet::new();
        leaked.insert(k1);
        let blast = resp
            .declare(
                Declaration {
                    incident_id: "inc-kc".to_owned(),
                    server: "srv-honest".to_owned(),
                    kind: IncidentKind::KeyCompromise { keys: leaked },
                    suspected_from,
                },
                now,
            )
            .map_err(|err| TestCaseError::fail(format!("declare failed: {err:?}")))?;

        prop_assert_eq!(blast.cause, Cause::KeyCompromise);
        prop_assert!(!blast.cause.server_hostile());
        prop_assert_eq!(resp.incident_count(), 1);
        prop_assert_eq!(resp.hostile_incident_count(), 0);
        prop_assert_eq!(blast.record_count(), 2);
        prop_assert_eq!(blast.count_in_window(Window::Prior), 1);
        prop_assert_eq!(blast.count_in_window(Window::Suspect), 1);
        prop_assert_eq!(
            blast.count_in_window(Window::Prior) + blast.count_in_window(Window::Suspect),
            blast.record_count()
        );
        prop_assert!(blast.in_window(Window::Prior).contains("rec-prior"));
        prop_assert!(blast.in_window(Window::Suspect).contains("rec-suspect"));
        prop_assert!(!blast.records.contains_key("rec-clean"));

        prop_assert_eq!(
            resp.historical_validity("rec-prior"),
            Some(HistoricalValidity::Indeterminate)
        );
        prop_assert_eq!(
            resp.historical_validity("rec-suspect"),
            Some(HistoricalValidity::Indeterminate)
        );
        prop_assert_eq!(
            resp.historical_validity("rec-clean"),
            Some(HistoricalValidity::Valid)
        );

        prop_assert_eq!(resp.decision(&k1, "srv-honest", now), Err(Refusal::RevokedKey));
        prop_assert_eq!(resp.decision(&k2, "srv-honest", now), Ok(()));

        // Duplicate incident id is rejected cleanly.
        let mut leaked2 = BTreeSet::new();
        leaked2.insert(k1);
        let dup = resp.declare(
            Declaration {
                incident_id: "inc-kc".to_owned(),
                server: "srv-honest".to_owned(),
                kind: IncidentKind::KeyCompromise { keys: leaked2 },
                suspected_from,
            },
            now,
        );
        prop_assert_eq!(dup, Err(TakeoverError::DuplicateIncident("inc-kc".to_owned())));
    }

    #[test]
    fn server_takeover_and_undetermined_block_peer_and_late_rotated_keys(
        is_undetermined in any::<bool>(),
        k1 in any::<[u8; 32]>(),
        k2 in any::<[u8; 32]>(),
        k_late in any::<[u8; 32]>(),
        k_other in any::<[u8; 32]>(),
        suspected_from in 10_u64..5_000_u64,
    ) {
        prop_assume!(
            k1 != k2
                && k1 != k_late
                && k2 != k_late
                && k_other != k1
                && k_other != k2
                && k_other != k_late
        );

        let mut resp = TakeoverResponder::new();
        resp.enroll_server("srv-hostile", k1, 0)
            .map_err(|err| TestCaseError::fail(format!("enroll failed: {err:?}")))?;
        resp.rotate("srv-hostile", k2, 5, 5)
            .map_err(|err| TestCaseError::fail(format!("rotate failed: {err:?}")))?;

        let kind = if is_undetermined {
            IncidentKind::Undetermined
        } else {
            IncidentKind::ServerTakeover
        };
        let expected_cause = if is_undetermined {
            Cause::Indeterminate
        } else {
            Cause::ServerTakeover
        };
        let now = suspected_from.saturating_add(20);
        let blast = resp
            .declare(
                Declaration {
                    incident_id: "inc-hostile".to_owned(),
                    server: "srv-hostile".to_owned(),
                    kind,
                    suspected_from,
                },
                now,
            )
            .map_err(|err| TestCaseError::fail(format!("declare failed: {err:?}")))?;

        prop_assert_eq!(blast.cause, expected_cause);
        prop_assert!(blast.cause.server_hostile());
        prop_assert_eq!(resp.hostile_incident_count(), 1);

        // Both original keys are revoked even when relayed by another peer.
        prop_assert_eq!(resp.decision(&k1, "relay-peer", now), Err(Refusal::RevokedKey));
        prop_assert_eq!(resp.decision(&k2, "relay-peer", now), Err(Refusal::RevokedKey));
        // The server itself is disabled even with an unrevoked key.
        prop_assert_eq!(resp.decision(&k_other, "srv-hostile", now), Err(Refusal::DisabledPeer));

        // Rotating a brand-new key onto the taken-over server still fails with HostileLineage.
        resp.rotate("srv-hostile", k_late, now.saturating_add(1), 5)
            .map_err(|err| TestCaseError::fail(format!("late rotate failed: {err:?}")))?;
        prop_assert_eq!(
            resp.decision(&k_late, "relay-peer", now.saturating_add(2)),
            Err(Refusal::HostileLineage)
        );
    }

    #[test]
    fn blast_radius_ignores_backdated_issuer_claimed_at(
        k1 in any::<[u8; 32]>(),
        obj in any::<[u8; 32]>(),
        suspected_from in 50_u64..10_000_u64,
        admit_delta in 0_u64..1_000_u64,
        backdated_claim in 0_u64..50_u64,
    ) {
        let admitted_at = suspected_from.saturating_add(admit_delta);
        let now = admitted_at.saturating_add(5);
        let mut resp = TakeoverResponder::new();
        resp.enroll_server("srv-backdate", k1, 0)
            .map_err(|err| TestCaseError::fail(format!("enroll failed: {err:?}")))?;
        resp.admit(
            "rec-backdated",
            obj,
            k1,
            "srv-backdate",
            admitted_at,
            Some(backdated_claim),
            b"backdated-payload".to_vec(),
        )
        .map_err(|err| TestCaseError::fail(format!("admit failed: {err:?}")))?;

        let blast = resp
            .declare(
                Declaration {
                    incident_id: "inc-backdate".to_owned(),
                    server: "srv-backdate".to_owned(),
                    kind: IncidentKind::ServerTakeover,
                    suspected_from,
                },
                now,
            )
            .map_err(|err| TestCaseError::fail(format!("declare failed: {err:?}")))?;

        let exposure = blast
            .records
            .get("rec-backdated")
            .ok_or_else(|| TestCaseError::fail("missing rec-backdated in blast radius"))?;
        prop_assert_eq!(exposure.window, Window::Suspect);
        let quarantined = matches!(exposure.status, RecordStatus::Quarantined { .. });
        prop_assert!(quarantined);
    }

    #[test]
    fn takeover_revalidation_blocks_hostile_lineage_and_accepts_external_or_witness(
        seed_hostile in any::<[u8; 32]>(),
        seed_late in any::<[u8; 32]>(),
        seed_external in any::<[u8; 32]>(),
        payload_a in prop::collection::vec(any::<u8>(), 1..64),
        payload_b in prop::collection::vec(any::<u8>(), 1..64),
        suspected_from in 10_u64..2_000_u64,
    ) {
        let (_sk_h, vk_h) = key_from_seed(seed_hostile);
        let (sk_late, vk_late) = key_from_seed(seed_late);
        let (sk_ext, vk_ext) = key_from_seed(seed_external);
        prop_assume!(vk_h != vk_late && vk_h != vk_ext && vk_late != vk_ext);

        let admitted_at = suspected_from.saturating_add(5);
        let now = admitted_at.saturating_add(10);

        let mut resp = TakeoverResponder::new();
        resp.enroll_server("srv-x", vk_h, 0)
            .map_err(|err| TestCaseError::fail(format!("enroll failed: {err:?}")))?;
        resp.admit("rec-a", [1_u8; 32], vk_h, "srv-x", admitted_at, None, payload_a.clone())
            .map_err(|err| TestCaseError::fail(format!("admit rec-a failed: {err:?}")))?;
        resp.admit("rec-b", [2_u8; 32], vk_h, "srv-x", admitted_at, None, payload_b.clone())
            .map_err(|err| TestCaseError::fail(format!("admit rec-b failed: {err:?}")))?;

        resp.declare(
            Declaration {
                incident_id: "inc-takeover".to_owned(),
                server: "srv-x".to_owned(),
                kind: IncidentKind::ServerTakeover,
                suspected_from,
            },
            now,
        )
        .map_err(|err| TestCaseError::fail(format!("declare failed: {err:?}")))?;

        resp.rotate("srv-x", vk_late, now.saturating_add(1), 5)
            .map_err(|err| TestCaseError::fail(format!("late rotate failed: {err:?}")))?;

        // Late-rotated key from hostile server's lineage cannot attest.
        let hostile_sig = sk_late.sign(&payload_a).to_bytes();
        let blocked = resp.revalidate(
            "rec-a",
            &RevalidationEvidence::Reattested {
                key: vk_late,
                signature: hostile_sig,
            },
            now.saturating_add(2),
        );
        prop_assert_eq!(blocked, Err(TakeoverError::AttestingKeyInHostileLineage));

        // Independent good-through witness clears rec-a.
        let cleared_a = resp.revalidate(
            "rec-a",
            &RevalidationEvidence::WitnessedGoodThrough {
                through: admitted_at,
            },
            now.saturating_add(3),
        );
        prop_assert_eq!(cleared_a, Ok(RevalidationMethod::IndependentWitness));
        prop_assert_eq!(resp.historical_validity("rec-a"), Some(HistoricalValidity::Valid));

        // Unrevoked external key outside hostile lineage clears rec-b.
        let ext_sig = sk_ext.sign(&payload_b).to_bytes();
        let cleared_b = resp.revalidate(
            "rec-b",
            &RevalidationEvidence::Reattested {
                key: vk_ext,
                signature: ext_sig,
            },
            now.saturating_add(4),
        );
        prop_assert_eq!(cleared_b, Ok(RevalidationMethod::Reattestation));
        prop_assert_eq!(resp.historical_validity("rec-b"), Some(HistoricalValidity::Valid));
    }

    #[test]
    fn key_compromise_allows_honest_servers_unrevoked_key_to_reattest(
        seed_leaked in any::<[u8; 32]>(),
        seed_good in any::<[u8; 32]>(),
        payload in prop::collection::vec(any::<u8>(), 1..64),
        suspected_from in 10_u64..2_000_u64,
    ) {
        let (_sk_leaked, vk_leaked) = key_from_seed(seed_leaked);
        let (sk_good, vk_good) = key_from_seed(seed_good);
        prop_assume!(vk_leaked != vk_good);

        let admitted_at = suspected_from.saturating_add(5);
        let now = admitted_at.saturating_add(10);

        let mut resp = TakeoverResponder::new();
        resp.enroll_server("srv-good", vk_leaked, 0)
            .map_err(|err| TestCaseError::fail(format!("enroll failed: {err:?}")))?;
        resp.rotate("srv-good", vk_good, 5, 5)
            .map_err(|err| TestCaseError::fail(format!("rotate failed: {err:?}")))?;
        resp.admit("rec-kc", [9_u8; 32], vk_leaked, "srv-good", admitted_at, None, payload.clone())
            .map_err(|err| TestCaseError::fail(format!("admit failed: {err:?}")))?;

        let mut leaked = BTreeSet::new();
        leaked.insert(vk_leaked);
        resp.declare(
            Declaration {
                incident_id: "inc-kc-reatt".to_owned(),
                server: "srv-good".to_owned(),
                kind: IncidentKind::KeyCompromise { keys: leaked },
                suspected_from,
            },
            now,
        )
        .map_err(|err| TestCaseError::fail(format!("declare failed: {err:?}")))?;

        let sig = sk_good.sign(&payload).to_bytes();
        let method = resp.revalidate(
            "rec-kc",
            &RevalidationEvidence::Reattested {
                key: vk_good,
                signature: sig,
            },
            now.saturating_add(1),
        );
        prop_assert_eq!(method, Ok(RevalidationMethod::Reattestation));
        prop_assert_eq!(resp.historical_validity("rec-kc"), Some(HistoricalValidity::Valid));
    }
}

#[test]
fn b28_labels_and_hostility_match_contract() {
    assert!(!Cause::KeyCompromise.server_hostile());
    assert!(Cause::ServerTakeover.server_hostile());
    assert!(Cause::Indeterminate.server_hostile());
    assert_eq!(Cause::KeyCompromise.label(), "key_compromise");
    assert_eq!(Cause::ServerTakeover.label(), "server_takeover");
    assert_eq!(Cause::Indeterminate.label(), "indeterminate");
    assert_eq!(Window::Prior.label(), "prior");
    assert_eq!(Window::Suspect.label(), "suspect");
    assert_eq!(Refusal::RevokedKey.label(), "revoked_key");
    assert_eq!(Refusal::DisabledPeer.label(), "disabled_peer");
    assert_eq!(Refusal::HostileLineage.label(), "hostile_lineage");
}
