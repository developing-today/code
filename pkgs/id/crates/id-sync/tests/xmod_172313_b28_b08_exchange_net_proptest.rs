//! Cross-module property-based tests for `b28_takeover_response`,
//! `b08_sync_scope`, and `federation::exchange_net` (Run 20261224-172313).
//!
//! Refs #4406, #20785.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeSet;

use ed25519_dalek::SigningKey;
use id_sync::federation::exchange_net::{
    EXCHANGE_ALPN, WireEnvelope, WireExclusion, from_wire_outcome, to_wire_outcome,
};
use id_sync::federation::slices::b07_conflict_report::{IngestError, IngestOutcome};
use id_sync::federation::slices::b08_sync_scope::{
    Exclusion, ScopedRecord, SyncScopeConfig, plan_exchange, within_capacity,
};
use id_sync::federation::slices::b28_takeover_response::{
    Cause, Declaration, IncidentKind, TakeoverError, TakeoverResponder, Window,
};
use id_sync::federation::slices::b31_peer_classes::{
    GateEvidence, Operation, PeerClass, PeerPolicy,
};
use id_sync::federation::slices::b32_ingest_gate::{Envelope, RejectReason, sign_envelope};
use proptest::prelude::*;

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    #[test]
    fn b28_takeover_response_enroll_admit_declare_and_blast_radius(
        k1_seed in any::<[u8; 32]>(),
        k2_seed in any::<[u8; 32]>(),
        obj1 in any::<[u8; 32]>(),
        obj2 in any::<[u8; 32]>(),
        t0 in 100u64..10_000,
        hostile in any::<bool>(),
    ) {
        let vk1 = SigningKey::from_bytes(&k1_seed).verifying_key().to_bytes();
        let vk2 = SigningKey::from_bytes(&k2_seed).verifying_key().to_bytes();
        prop_assume!(vk1 != vk2);

        let mut resp = TakeoverResponder::new();
        resp.enroll_server("srv-a", vk1, t0).expect("enroll srv-a");
        prop_assert!(resp.is_server_enrolled("srv-a"));
        prop_assert_eq!(resp.server_count(), 1);
        prop_assert_eq!(
            resp.enroll_server("srv-a", vk2, t0 + 1),
            Err(TakeoverError::DuplicateServer("srv-a".to_owned()))
        );

        resp.rotate("srv-a", vk2, t0 + 10, 20).expect("rotate srv-a");
        resp.admit("rec-pre", obj1, vk1, "srv-a", t0 + 5, None, vec![1, 2])
            .expect("admit pre-window");
        resp.admit("rec-in", obj2, vk2, "srv-a", t0 + 25, None, vec![3, 4])
            .expect("admit in-window");

        // Suspicion after detection must fail closed.
        let bad_decl = Declaration {
            incident_id: "inc-bad".to_owned(),
            server: "srv-a".to_owned(),
            kind: IncidentKind::ServerTakeover,
            suspected_from: t0 + 500,
        };
        prop_assert_eq!(
            resp.declare(bad_decl, t0 + 100),
            Err(TakeoverError::SuspicionAfterDetection)
        );

        let kind = if hostile {
            IncidentKind::ServerTakeover
        } else {
            IncidentKind::KeyCompromise {
                keys: BTreeSet::from([vk2]),
            }
        };
        let blast = resp
            .declare(
                Declaration {
                    incident_id: "inc-1".to_owned(),
                    server: "srv-a".to_owned(),
                    kind,
                    suspected_from: t0 + 20,
                },
                t0 + 40,
            )
            .expect("declare incident");

        prop_assert_eq!(resp.incident_count(), 1);
        if hostile {
            prop_assert_eq!(blast.cause, Cause::ServerTakeover);
            prop_assert!(blast.cause.server_hostile());
            prop_assert_eq!(resp.hostile_incident_count(), 1);
            prop_assert!(resp.decision(&vk1, "srv-a", t0 + 41).is_err());
        } else {
            prop_assert_eq!(blast.cause, Cause::KeyCompromise);
            prop_assert!(!blast.cause.server_hostile());
            prop_assert_eq!(resp.hostile_incident_count(), 0);
        }
        prop_assert!(resp.decision(&vk2, "srv-a", t0 + 41).is_err());
        prop_assert_eq!(
            blast.record_count(),
            blast.count_in_window(Window::PriorToSuspicion)
                + blast.count_in_window(Window::DuringIncident)
        );
    }

    #[test]
    fn b08_sync_scope_convergence_and_capacity_bounds(
        count in 1usize..10,
        cap in 1usize..6,
        now in 1_000u64..100_000,
    ) {
        let cfg = SyncScopeConfig::new("world/alpha", "domain-1")
            .with_capacity(cap)
            .with_retention(500);

        let records: Vec<ScopedRecord> = (0..count)
            .map(|i| {
                ScopedRecord::live(
                    format!("rec-{i:02}"),
                    "world/alpha",
                    "domain-1",
                    true,
                    now - (count - i) as u64,
                    None,
                    format!("dig-{i:02}"),
                )
            })
            .collect();

        let (kept, overflow) = within_capacity(&records, cap);
        prop_assert_eq!(kept.len() + overflow.len(), records.len());
        prop_assert!(kept.len() <= cap);

        let policy = PeerPolicy {
            peer_id: "peer-1".to_owned(),
            class: PeerClass::FullyTrusted,
            operations: BTreeSet::from([Operation::AcceptData, Operation::SendData]),
            relay_granted: false,
            scope: "world/alpha".to_owned(),
            policy_version: 1,
            valid_from: None,
            expires_at: None,
        };

        // Identical live sets converge with zero pending transfers.
        let same_plan = plan_exchange(&cfg, &records, &records, Some(&policy), &GateEvidence::all_pass(), now);
        prop_assert!(same_plan.converged());
        prop_assert_eq!(same_plan.pending_transfer_count(), 0);

        // Local-only live records produce push_content bounded by capacity.
        let push_plan = plan_exchange(&cfg, &records, &[], Some(&policy), &GateEvidence::all_pass(), now);
        prop_assert!(push_plan.push_content.len() <= cap);
    }

    #[test]
    fn exchange_net_wire_envelope_exclusion_and_outcome_roundtrip(
        seed in any::<[u8; 32]>(),
        event_id in any::<[u8; 32]>(),
        payload in prop::collection::vec(any::<u8>(), 1..64),
        issued_at in 1u64..100_000,
    ) {
        prop_assert!(!EXCHANGE_ALPN.is_empty());

        let sk = SigningKey::from_bytes(&seed);
        let env = sign_envelope(&sk, "peer-x", "world/alpha", &payload, event_id, issued_at);
        let wire = WireEnvelope::from(&env);
        let roundtripped = Envelope::from(wire);
        prop_assert_eq!(roundtripped, env);

        for excl in [
            Exclusion::ScopeMismatch,
            Exclusion::Unauthorized,
            Exclusion::Expired,
            Exclusion::PolicyDenied,
            Exclusion::CrossTrustDomain,
        ] {
            let we = WireExclusion::from(&excl);
            prop_assert_eq!(Exclusion::from(we), excl);
        }

        let err_res: Result<IngestOutcome, IngestError> = Err(IngestError::Gate(RejectReason::Stale));
        let wire_res = to_wire_outcome(&err_res);
        prop_assert_eq!(from_wire_outcome(wire_res), err_res);
    }
}
