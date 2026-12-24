//! Property-based tests for `federation::slices::b31_peer_classes`
//! and `envelope_outbox`.
//!
//! Refs #4406, #20785.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, missing_docs)]

use std::collections::BTreeSet;

use ed25519_dalek::SigningKey;
use id_sync::artifact::SignedArtifact;
use id_sync::envelope_outbox::{Finish, MAX_ATTEMPTS, Outbox, Outcome};
use id_sync::federation::slices::b31_peer_classes::{
    Decision, DenyReason, Direction, GateEvidence, Operation, PeerClass, PeerPolicy, decide,
};
use proptest::prelude::*;

fn all_ops() -> BTreeSet<Operation> {
    [
        Operation::AcceptData,
        Operation::SendData,
        Operation::QueryRelay,
        Operation::CompletenessAuthority,
        Operation::CrossTenantAccess,
    ]
    .into_iter()
    .collect()
}

proptest! {
    #[test]
    fn b31_peer_classes_never_bypass_gate_or_grant_forbidden_ops(
        class_idx in 0usize..4,
        relay_granted in any::<bool>(),
        sig_ok in any::<bool>(),
        signer_ok in any::<bool>(),
        sem_ok in any::<bool>(),
        scope_ok in any::<bool>(),
        now in 100u64..10_000,
    ) {
        let classes = [
            PeerClass::FullyTrusted,
            PeerClass::SendOnly,
            PeerClass::AcceptSignedFrom,
            PeerClass::Unknown,
        ];
        let class = classes[class_idx];
        let policy = PeerPolicy {
            peer_id: "peer-1".to_owned(),
            class,
            operations: all_ops(),
            relay_granted,
            scope: "world".to_owned(),
            policy_version: 1,
            valid_from: Some(50),
            expires_at: Some(20_000),
        };
        let gate = GateEvidence {
            signature_valid: sig_ok,
            signer_authorized: signer_ok,
            semantically_valid: sem_ok,
            scope_authorized: scope_ok,
        };

        // Unknown policy or expired policy always denies as UnknownPeer
        prop_assert_eq!(
            decide(None, Operation::SendData, Direction::Outbound, &GateEvidence::all_pass(), now),
            Decision::Deny(DenyReason::UnknownPeer)
        );
        prop_assert_eq!(
            decide(Some(&policy), Operation::SendData, Direction::Outbound, &GateEvidence::all_pass(), 20_000),
            Decision::Deny(DenyReason::UnknownPeer)
        );

        // CompletenessAuthority and CrossTenantAccess are never granted by any class
        if class != PeerClass::Unknown {
            prop_assert_eq!(
                decide(Some(&policy), Operation::CompletenessAuthority, Direction::Inbound, &GateEvidence::all_pass(), now),
                Decision::Deny(DenyReason::NotGrantedByClass)
            );
            prop_assert_eq!(
                decide(Some(&policy), Operation::CrossTenantAccess, Direction::Inbound, &GateEvidence::all_pass(), now),
                Decision::Deny(DenyReason::NotGrantedByClass)
            );
        }

        // AcceptData never bypasses GateEvidence even for FullyTrusted
        let acc = decide(Some(&policy), Operation::AcceptData, Direction::Inbound, &gate, now);
        match class {
            PeerClass::Unknown => prop_assert_eq!(acc, Decision::Deny(DenyReason::UnknownPeer)),
            PeerClass::SendOnly => prop_assert_eq!(acc, Decision::Deny(DenyReason::ClassForbids)),
            PeerClass::FullyTrusted | PeerClass::AcceptSignedFrom => {
                if gate.passed() {
                    prop_assert_eq!(acc, Decision::Allow);
                } else {
                    prop_assert_eq!(acc, Decision::Deny(DenyReason::GateNotPassed));
                }
            }
        }

        // SendData directionality
        let snd = decide(Some(&policy), Operation::SendData, Direction::Outbound, &GateEvidence::all_pass(), now);
        match class {
            PeerClass::Unknown => prop_assert_eq!(snd, Decision::Deny(DenyReason::UnknownPeer)),
            PeerClass::AcceptSignedFrom => prop_assert_eq!(snd, Decision::Deny(DenyReason::ClassForbids)),
            PeerClass::FullyTrusted | PeerClass::SendOnly => prop_assert_eq!(snd, Decision::Allow),
        }

        // QueryRelay requires explicit relay_granted
        if class == PeerClass::FullyTrusted {
            let qr = decide(Some(&policy), Operation::QueryRelay, Direction::Outbound, &GateEvidence::all_pass(), now);
            if relay_granted {
                prop_assert_eq!(qr, Decision::Allow);
            } else {
                prop_assert_eq!(qr, Decision::Deny(DenyReason::NotGrantedByClass));
            }
        }
    }

    #[test]
    fn envelope_outbox_retry_backoff_giveup_and_persistence(
        author_seed in any::<[u8; 32]>(),
        target_seed in any::<[u8; 32]>(),
        t0 in 10_000u64..1_000_000,
    ) {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("outbox.jsonl");

        let author_sk = SigningKey::from_bytes(&author_seed);
        let target_key = iroh_base::SecretKey::from_bytes(&target_seed).public().to_string();
        let art = SignedArtifact::sign(
            &author_sk,
            1,
            "",
            "document",
            serde_json::json!({ "media_type": "application/json", "content": { "k": 1 } }),
        ).unwrap();

        let mut outbox = Outbox::open(&path).unwrap();
        outbox.enqueue_artifact(&target_key, art).unwrap();
        let due = outbox.due(t0);
        prop_assert_eq!(due.len(), 1);
        let id = due[0].clone();

        // Repeated retries advance attempts and eventually finish with GaveUp at MAX_ATTEMPTS
        let mut now = t0;
        for attempt in 1..=MAX_ATTEMPTS {
            outbox.record(&id, now, Outcome::Retry("transient".to_owned())).unwrap();
            let entry = outbox.entry(&id).expect("entry present");
            prop_assert_eq!(entry.attempts, attempt);
            if attempt < MAX_ATTEMPTS {
                prop_assert!(entry.finish.is_none());
                prop_assert!(entry.next_at > now);
                now = entry.next_at;
            } else {
                prop_assert_eq!(entry.finish, Some(Finish::GaveUp));
            }
        }

        // Persisted finish state survives reopen
        let reopened = Outbox::open(&path).unwrap();
        prop_assert_eq!(reopened.entry(&id).and_then(|e| e.finish), Some(Finish::GaveUp));
        prop_assert!(reopened.due(now + 100_000).is_empty());
    }
}
