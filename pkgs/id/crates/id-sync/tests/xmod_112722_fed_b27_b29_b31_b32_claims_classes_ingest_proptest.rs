#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, missing_docs)]

use std::collections::BTreeSet;

use ed25519_dalek::SigningKey;
use id_sync::federation::slices::b27_claim_log::{
    CLAIM_DOMAIN, EventBody, EventKind, SignedEvent, sign_event,
};
use id_sync::federation::slices::b29_receipt_contradiction::{
    COMMITMENT_DOMAIN, CommitmentBody, ContradictionCounter, RecipientSet, sign_commitment,
};
use id_sync::federation::slices::b31_peer_classes::{
    Decision, Direction, GateEvidence, Operation, PeerClass, PeerPolicy, decide,
};
use id_sync::federation::slices::b32_ingest_gate::{
    FreshnessWindow, IngestGate, IngressPath, SignerAuthorization, payload_digest, sign_envelope,
};
use proptest::prelude::*;

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn b31_unknown_peer_class_always_denied_even_with_passing_gate_evidence(
        op_idx in 0usize..5,
        now in 0u64..100_000,
    ) {
        let ops = [
            Operation::AcceptData,
            Operation::SendData,
            Operation::QueryRelay,
            Operation::CompletenessAuthority,
            Operation::CrossTenantAccess,
        ];
        let op = ops[op_idx];
        let mut allowed = BTreeSet::new();
        for &o in &ops {
            allowed.insert(o);
        }
        let policy = PeerPolicy {
            peer_id: "unknown-peer".to_owned(),
            class: PeerClass::Unknown,
            operations: allowed,
            relay_granted: true,
            scope: "world.sync".to_owned(),
            policy_version: 1,
            valid_from: None,
            expires_at: None,
        };
        let decision = decide(Some(&policy), op, op.direction(), &GateEvidence::all_pass(), now);
        prop_assert!(matches!(decision, Decision::Deny(_)));
    }

    #[test]
    fn b31_policy_validity_window_gates_operations_cleanly(
        valid_from in 100u64..10_000,
        duration in 1u64..5_000,
    ) {
        let expires_at = valid_from + duration;
        let mut ops = BTreeSet::new();
        ops.insert(Operation::AcceptData);
        let policy = PeerPolicy {
            peer_id: "peer-1".to_owned(),
            class: PeerClass::AcceptSignedFrom,
            operations: ops,
            relay_granted: false,
            scope: "world.sync".to_owned(),
            policy_version: 1,
            valid_from: Some(valid_from),
            expires_at: Some(expires_at),
        };
        prop_assert!(!policy.in_force_at(valid_from - 1));
        prop_assert!(policy.in_force_at(valid_from));
        prop_assert!(policy.in_force_at(expires_at - 1));
        prop_assert!(!policy.in_force_at(expires_at));

        prop_assert_eq!(
            decide(
                Some(&policy),
                Operation::AcceptData,
                Direction::Inbound,
                &GateEvidence::all_pass(),
                valid_from,
            ),
            Decision::Allow
        );
        prop_assert!(matches!(
            decide(
                Some(&policy),
                Operation::AcceptData,
                Direction::Inbound,
                &GateEvidence::all_pass(),
                expires_at,
            ),
            Decision::Deny(_)
        ));
    }

    #[test]
    fn b32_ingest_gate_admits_signed_b27_claim_once_and_rejects_replay_across_paths(
        signer_seed in any::<[u8; 32]>(),
        event_id in any::<[u8; 32]>(),
        policy_digest in any::<[u8; 32]>(),
        statement in prop::collection::vec(any::<u8>(), 1..=64),
        now in 1_000u64..50_000,
        path_idx in 0usize..5,
    ) {
        prop_assert_ne!(CLAIM_DOMAIN, COMMITMENT_DOMAIN);
        let sk = SigningKey::from_bytes(&signer_seed);
        let vk = sk.verifying_key().to_bytes();

        let body = EventBody {
            event_id,
            kind: EventKind::Claim,
            author: "peer-a".to_owned(),
            author_key: vk,
            subject: "peer-b".to_owned(),
            in_reply_to: None,
            statement,
            issued_at: now,
            policy_digest,
            expires_at: now + 3_600,
        };
        let signed = sign_event(&body, &sk);
        let wire = signed.encode();
        prop_assert_eq!(SignedEvent::decode(&wire).unwrap(), signed);

        let mut scopes = BTreeSet::new();
        scopes.insert("world.claims".to_owned());
        let mut gate = IngestGate::new(
            vec![SignerAuthorization {
                identity: "peer-a".to_owned(),
                verifying_key: vk,
                scopes,
            }],
            FreshnessWindow {
                max_age: 600,
                max_future_skew: 30,
            },
        );
        let env = sign_envelope(&sk, "peer-a", "world.claims", &wire, event_id, now);
        prop_assert_eq!(env.payload_digest, payload_digest(&wire));

        let path = IngressPath::ALL[path_idx];
        prop_assert!(gate.admit(path, &env, now).is_ok());
        prop_assert!(gate.is_admitted(&event_id));
        prop_assert_eq!(gate.admitted_count(), 1);

        // Re-submitting the same envelope over any ingress path must be rejected.
        let other_path = IngressPath::ALL[(path_idx + 1) % IngressPath::ALL.len()];
        prop_assert!(gate.admit(other_path, &env, now).is_err());
    }

    #[test]
    fn b29_recipient_set_membership_and_counter_baseline(
        signer_seed in any::<[u8; 32]>(),
        transfer_id in any::<[u8; 32]>(),
        payload_hash in any::<[u8; 32]>(),
        policy_digest in any::<[u8; 32]>(),
        auth in any::<[u8; 32]>(),
        keys in prop::collection::vec(any::<[u8; 32]>(), 1..=6),
        now in 1_000u64..50_000,
    ) {
        let sk = SigningKey::from_bytes(&signer_seed);
        let vk = sk.verifying_key().to_bytes();
        let set = RecipientSet::Exact(keys.clone());
        for k in &keys {
            prop_assert!(set.contains(k));
        }

        let body = CommitmentBody {
            transfer_id,
            payload_digest: payload_hash,
            recipients: set,
            scope: "world.transfer".to_owned(),
            policy_digest,
            authorization: auth,
            issued_at: now,
            valid_from: now,
            valid_until: now + 1_000,
            retention_policy: policy_digest,
            retention_expires: now + 5_000,
            signer: "peer-a".to_owned(),
            signer_key: vk,
        };
        let signed = sign_commitment(&body, &sk);
        prop_assert_eq!(signed.body, body);

        let counter = ContradictionCounter::new();
        prop_assert_eq!(counter.count_attributable("peer-a", now), 0);
        prop_assert!(!counter.meets_threshold("peer-a", 1, now));
    }
}
