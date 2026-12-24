//! Property-based tests spanning `b22_loop_inform`, `b24_topology_probe`,
//! `b28_takeover_response`, `b31_peer_classes`, and `b32_ingest_gate` (`id-sync`, Wave 2).

use std::collections::BTreeSet;

use ed25519_dalek::SigningKey;
use id_sync::federation::slices::b22_loop_inform::NoticeKind;
use id_sync::federation::slices::b23_routing_state::LinkStatus;
use id_sync::federation::slices::b24_topology_probe::Evidence;
use id_sync::federation::slices::b28_takeover_response::{Cause, TakeoverResponder};
use id_sync::federation::slices::b31_peer_classes::{
    Decision, DenyReason, Direction, GateEvidence, Operation, PeerClass, PeerPolicy, decide,
};
use id_sync::federation::slices::b32_ingest_gate::{
    FreshnessWindow, IngestGate, IngressPath, SignerAuthorization, sign_envelope,
};
use proptest::prelude::*;

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    #[test]
    fn b31_peer_classes_window_and_gate_invariants(
        valid_from in 10_u64..1000,
        span in 1_u64..1000,
        sig_ok in any::<bool>(),
        signer_ok in any::<bool>(),
        sem_ok in any::<bool>(),
        scope_ok in any::<bool>(),
    ) {
        let expires_at = valid_from.saturating_add(span);
        let policy = PeerPolicy {
            peer_id: "peer-1".to_owned(),
            class: PeerClass::Unknown,
            operations: BTreeSet::new(),
            relay_granted: false,
            scope: "scope-1".to_owned(),
            policy_version: 1,
            valid_from: Some(valid_from),
            expires_at: Some(expires_at),
        };
        prop_assert!(!policy.in_force_at(valid_from - 1));
        prop_assert!(policy.in_force_at(valid_from));
        prop_assert!(!policy.in_force_at(expires_at));

        let gate = GateEvidence {
            signature_valid: sig_ok,
            signer_authorized: signer_ok,
            semantically_valid: sem_ok,
            scope_authorized: scope_ok,
        };
        let expected_failed =
            usize::from(!sig_ok) + usize::from(!signer_ok) + usize::from(!sem_ok) + usize::from(!scope_ok);
        prop_assert_eq!(gate.failed_count(), expected_failed);
        prop_assert_eq!(gate.passed(), expected_failed == 0);

        // Unknown peer class always fails closed even with passing gate evidence.
        let decision = decide(
            Some(&policy),
            Operation::QueryRelay,
            Direction::Outbound,
            &GateEvidence::all_pass(),
            valid_from,
        );
        prop_assert_eq!(decision, Decision::Deny(DenyReason::UnknownPeer));
        prop_assert!(!decision.is_allowed());
    }

    #[test]
    fn b32_ingest_gate_admission_replay_and_freshness(
        seed in any::<[u8; 32]>(),
        event_id in any::<[u8; 32]>(),
        payload in prop::collection::vec(any::<u8>(), 1..96),
        issued_at in 100_u64..10_000,
        max_age in 1_u64..500,
        max_skew in 0_u64..200,
        path_idx in 0_usize..5,
    ) {
        let key = SigningKey::from_bytes(&seed);
        let vk = key.verifying_key().to_bytes();
        let mut scopes = BTreeSet::new();
        scopes.insert("scope-a".to_owned());

        let freshness = FreshnessWindow {
            max_age,
            max_future_skew: max_skew,
        };
        prop_assert!(freshness.is_within(issued_at, issued_at));
        prop_assert!(freshness.is_within(issued_at, issued_at.saturating_add(max_age)));
        prop_assert!(!freshness.is_within(issued_at, issued_at.saturating_add(max_age).saturating_add(1)));

        let mut gate = IngestGate::new(
            vec![SignerAuthorization {
                identity: "signer-a".to_owned(),
                verifying_key: vk,
                scopes,
            }],
            freshness,
        );
        let env = sign_envelope(&key, "signer-a", "scope-a", &payload, event_id, issued_at);
        let path = IngressPath::ALL[path_idx];

        prop_assert!(gate.admit(path, &env, issued_at).is_ok());
        prop_assert!(gate.is_admitted(&event_id));
        prop_assert_eq!(gate.admitted_count(), 1);

        let replay = gate.admit(path, &env, issued_at);
        prop_assert!(matches!(replay, Err(r) if r.is_replay()));
    }

    #[test]
    fn b22_b24_b28_evidence_ttl_and_responder_defaults(
        observed_at in 0_u64..100_000,
        ttl in 1_u64..10_000,
        rtt_ms in 1_u64..5_000,
    ) {
        let expires_at = observed_at.saturating_add(ttl);
        let ev = Evidence {
            status: LinkStatus::Reachable,
            observed_at,
            expires_at,
        };
        prop_assert!(ev.is_fresh(observed_at));
        prop_assert_eq!(ev.remaining_ttl(observed_at), ttl);
        prop_assert!(!ev.is_fresh(expires_at));
        prop_assert_eq!(ev.remaining_ttl(expires_at), 0);

        prop_assert!(NoticeKind::Loop.is_loop());
        prop_assert!(!NoticeKind::DuplicateInFlight.is_loop());
        prop_assert!(!Cause::KeyCompromise.server_hostile());
        prop_assert!(Cause::ServerTakeover.server_hostile());
        prop_assert!(Cause::Indeterminate.server_hostile());
        let responder = TakeoverResponder::new();
        prop_assert_eq!(responder.server_count(), 0);
        prop_assert_eq!(responder.incident_count(), 0);
    }
}
