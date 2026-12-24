//! Cross-module property-based invariants across federation slices
//! `b31_peer_classes` and `b32_ingest_gate` (Run 13).
//!
//! Verifies:
//! 1. `b32_ingest_gate::IngestGate` enforces identical signature, signer
//!    binding, scope authorization, freshness, and replay checks across all
//!    five `IngressPath` variants (`Local`, `Loopback`, `Internal`, `Hosted`,
//!    `Remote`), and never mutates admitted state on refusal.
//! 2. `b31_peer_classes::decide` enforces directional trust classes, never
//!    grants `CompletenessAuthority` or `CrossTenantAccess`, requires full
//!    `GateEvidence` even for `FullyTrusted`, and fails closed for unknown
//!    or out-of-window policies.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeSet;

use ed25519_dalek::SigningKey;
use id_sync::federation::slices::b31_peer_classes::{
    Decision, Direction, GateEvidence, Operation, PeerClass, PeerPolicy, decide,
};
use id_sync::federation::slices::b32_ingest_gate::{
    FreshnessWindow, IngestGate, IngressPath, RejectReason, SignerAuthorization, sign_envelope,
};
use proptest::prelude::*;

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn prop_b32_ingest_gate_path_independence_and_fail_closed(
        signer_seed in any::<[u8; 32]>(),
        rogue_seed in any::<[u8; 32]>(),
        event_id in any::<[u8; 32]>(),
        payload in prop::collection::vec(any::<u8>(), 1..64),
        scope in "[a-z][a-z0-9/]{1,16}",
        issued_at in 1_000u64..100_000,
        max_age in 10u64..1_000,
        max_future_skew in 1u64..100,
        path_idx in 0usize..5,
    ) {
        let key = SigningKey::from_bytes(&signer_seed);
        let vk = key.verifying_key().to_bytes();
        let path = IngressPath::ALL[path_idx];

        let auth = SignerAuthorization {
            identity: "peer-alpha".to_owned(),
            verifying_key: vk,
            scopes: BTreeSet::from([scope.clone()]),
        };
        let freshness = FreshnessWindow {
            max_age,
            max_future_skew,
        };
        let mut gate = IngestGate::new(vec![auth], freshness);
        let env = sign_envelope(&key, "peer-alpha", &scope, &payload, event_id, issued_at);
        let now = issued_at + (max_age / 2);

        // Unsigned fails closed with Unsigned.
        let mut unsigned = env.clone();
        unsigned.signature = None;
        prop_assert_eq!(gate.admit(path, &unsigned, now), Err(RejectReason::Unsigned));
        prop_assert_eq!(gate.admitted_count(), 0);

        // Signer mismatch fails closed with SignerMismatch.
        let mut wrong_identity = env.clone();
        wrong_identity.signer = "peer-impostor".to_owned();
        prop_assert!(matches!(
            gate.admit(path, &wrong_identity, now),
            Err(RejectReason::SignerMismatch { .. })
        ), "expected Err(SignerMismatch)");
        prop_assert_eq!(gate.admitted_count(), 0);

        // Unknown signer key fails closed with UnknownSigner.
        let rogue_key = SigningKey::from_bytes(&rogue_seed);
        if rogue_key.verifying_key().to_bytes() != vk {
            let rogue_env = sign_envelope(&rogue_key, "peer-rogue", &scope, &payload, event_id, issued_at);
            prop_assert_eq!(gate.admit(path, &rogue_env, now), Err(RejectReason::UnknownSigner));
            prop_assert_eq!(gate.admitted_count(), 0);
        }

        // Tampered payload fails closed without admitting.
        let mut tampered = env.clone();
        tampered.payload[0] ^= 0x01;
        prop_assert!(gate.admit(path, &tampered, now).is_err());
        prop_assert_eq!(gate.admitted_count(), 0);

        // Stale timestamp fails closed without admitting.
        prop_assert!(gate.admit(path, &env, issued_at + max_age + 1).is_err());
        prop_assert_eq!(gate.admitted_count(), 0);

        // Valid envelope admits cleanly on any ingress path and records the path.
        let admitted = gate.admit(path, &env, now).unwrap();
        prop_assert_eq!(admitted.event_id, event_id);
        prop_assert_eq!(admitted.path, path);
        prop_assert!(gate.is_admitted(&event_id));
        prop_assert_eq!(gate.admitted_count(), 1);

        // Replaying the same event_id on any path is refused.
        for replay_path in IngressPath::ALL {
            prop_assert!(gate.admit(replay_path, &env, now).is_err());
        }
        prop_assert_eq!(gate.admitted_count(), 1);
    }

    #[test]
    fn prop_b31_peer_class_matrix_fail_closed_invariants(
        class_idx in 0usize..4,
        sig_ok in any::<bool>(),
        auth_ok in any::<bool>(),
        sem_ok in any::<bool>(),
        scope_ok in any::<bool>(),
        relay_granted in any::<bool>(),
        now in 100u64..200,
    ) {
        let class = match class_idx {
            0 => PeerClass::FullyTrusted,
            1 => PeerClass::SendOnly,
            2 => PeerClass::AcceptSignedFrom,
            _ => PeerClass::Unknown,
        };
        let policy = PeerPolicy {
            peer_id: "peer-1".to_owned(),
            class,
            operations: BTreeSet::from([
                Operation::AcceptData,
                Operation::SendData,
                Operation::QueryRelay,
                Operation::CompletenessAuthority,
                Operation::CrossTenantAccess,
            ]),
            relay_granted,
            scope: "default".to_owned(),
            policy_version: 1,
            valid_from: Some(50),
            expires_at: Some(300),
        };
        let evidence = GateEvidence {
            signature_valid: sig_ok,
            signer_authorized: auth_ok,
            semantically_valid: sem_ok,
            scope_authorized: scope_ok,
        };

        // Never-granted operations stay denied across every class.
        prop_assert!(matches!(
            decide(Some(&policy), Operation::CompletenessAuthority, Direction::Inbound, &GateEvidence::all_pass(), now),
            Decision::Deny(_)
        ));
        prop_assert!(matches!(
            decide(Some(&policy), Operation::CrossTenantAccess, Direction::Inbound, &GateEvidence::all_pass(), now),
            Decision::Deny(_)
        ));

        // Inbound AcceptData requires a class that permits inbound AND all gate checks passing.
        let accept_res = decide(Some(&policy), Operation::AcceptData, Direction::Inbound, &evidence, now);
        let expect_accept = matches!(class, PeerClass::FullyTrusted | PeerClass::AcceptSignedFrom)
            && evidence.passed();
        prop_assert_eq!(accept_res == Decision::Allow, expect_accept);

        // Outbound SendData requires FullyTrusted or SendOnly.
        let send_res = decide(Some(&policy), Operation::SendData, Direction::Outbound, &evidence, now);
        let expect_send = matches!(class, PeerClass::FullyTrusted | PeerClass::SendOnly);
        prop_assert_eq!(send_res == Decision::Allow, expect_send);

        // No policy or expired policy fails closed.
        prop_assert!(matches!(
            decide(None, Operation::AcceptData, Direction::Inbound, &GateEvidence::all_pass(), now),
            Decision::Deny(_)
        ));
        prop_assert!(matches!(
            decide(Some(&policy), Operation::AcceptData, Direction::Inbound, &GateEvidence::all_pass(), 300),
            Decision::Deny(_)
        ));
    }
}
