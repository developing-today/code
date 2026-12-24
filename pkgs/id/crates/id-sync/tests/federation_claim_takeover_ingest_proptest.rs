#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

//! Cross-module property-based tests covering the universal ingest gate (B32),
//! tamper-evident rejection event log (B06), and signed public claim log (B27)
//! with signer binding (B05).

use std::collections::BTreeSet;

use ed25519_dalek::{Signer, SigningKey};
use id_sync::federation::slices::b05_signer_binding::BindingRegistry;
use id_sync::federation::slices::b06_rejection_events::{
    ObservedGate, policy_digest, verify_chain,
};
use id_sync::federation::slices::b27_claim_log::{
    ClaimError, ClaimLog, EventBody, EventKind, SignedEvent,
};
use id_sync::federation::slices::b32_ingest_gate::{
    FreshnessWindow, IngressPath, RejectReason, SignerAuthorization, sign_envelope,
};
use proptest::prelude::*;

fn arb_ingress_path() -> impl Strategy<Value = IngressPath> {
    prop_oneof![
        Just(IngressPath::Direct),
        Just(IngressPath::Gossip),
        Just(IngressPath::AntiEntropy),
        Just(IngressPath::Replay),
        Just(IngressPath::Local),
    ]
}

proptest! {
    #[test]
    fn observed_gate_records_verifiable_rejection_chain_and_enforces_replay(
        seed in any::<[u8; 32]>(),
        event_id in any::<[u8; 32]>(),
        payload in prop::collection::vec(any::<u8>(), 1..128),
        issued_at in 500u64..10_000,
        path in arb_ingress_path(),
    ) {
        let key = SigningKey::from_bytes(&seed);
        let mut scopes = BTreeSet::new();
        scopes.insert("scope-main".to_owned());
        let signers = vec![SignerAuthorization {
            identity: "alice".to_owned(),
            verifying_key: key.verifying_key().to_bytes(),
            scopes,
        }];
        let freshness = FreshnessWindow {
            max_age: 100,
            max_future_skew: 10,
        };
        let expected_policy = policy_digest(&signers, freshness);
        let mut observed = ObservedGate::new(signers, freshness);
        prop_assert_eq!(observed.policy_digest(), expected_policy);

        // 1. Valid envelope is admitted with zero rejections logged.
        let valid = sign_envelope(&key, "alice", "scope-main", &payload, event_id, issued_at);
        let adm = observed.admit(path, &valid, issued_at).unwrap();
        prop_assert_eq!(adm.signer, "alice");
        prop_assert_eq!(adm.event_id, event_id);
        prop_assert!(observed.log().is_empty());

        // 2. Replaying the exact same envelope is refused and appended to the rejection log.
        let replay_err = observed.admit(path, &valid, issued_at).unwrap_err();
        prop_assert_eq!(replay_err, RejectReason::Replay);

        // 3. Unauthorized scope is refused and appended with monotonic sequence & hash chain.
        let wrong_scope = sign_envelope(
            &key,
            "alice",
            "scope-forbidden",
            &payload,
            [event_id[0].wrapping_add(1); 32],
            issued_at,
        );
        let scope_err = observed.admit(path, &wrong_scope, issued_at).unwrap_err();
        prop_assert!(matches!(scope_err, RejectReason::NotAuthorized { .. }), "expected NotAuthorized");

        // 4. Stale envelope is refused and logged.
        let stale = sign_envelope(
            &key,
            "alice",
            "scope-main",
            &payload,
            [event_id[0].wrapping_add(2); 32],
            issued_at.saturating_sub(101),
        );
        let stale_err = observed.admit(path, &stale, issued_at).unwrap_err();
        prop_assert_eq!(stale_err, RejectReason::Stale);

        prop_assert_eq!(observed.log().len(), 3);
        prop_assert!(observed.log().verify_chain().is_ok());
        prop_assert!(verify_chain(observed.log().events()).is_ok());
        let counts = observed.log().counts();
        let total_counted: u64 = counts.values().copied().sum();
        prop_assert_eq!(total_counted, 3);
    }

    #[test]
    fn claim_log_enforces_bound_signatures_reply_subject_and_zero_reputation_delta(
        author_seed in any::<[u8; 32]>(),
        claim_id in any::<[u8; 32]>(),
        reply_id in any::<[u8; 32]>(),
        statement in prop::collection::vec(any::<u8>(), 1..64),
        issued_at in 100u64..10_000,
    ) {
        prop_assume!(claim_id != reply_id);
        let key = SigningKey::from_bytes(&author_seed);
        let vk = key.verifying_key().to_bytes();

        let mut bindings = BindingRegistry::new();
        bindings.bind("alice", vk).unwrap();

        let claim_body = EventBody {
            event_id: claim_id,
            kind: EventKind::Claim,
            author: "alice".to_owned(),
            author_key: vk,
            subject: "peer-subject".to_owned(),
            statement: statement.clone(),
            in_reply_to: None,
            issued_at,
            policy_digest: [0x11; 32],
            expires_at: issued_at.saturating_add(3600),
        };
        let claim_sig = key.sign(&claim_body.canonical_bytes()).to_bytes();
        let claim_event = SignedEvent {
            body: claim_body,
            signature: claim_sig,
        };
        let claim_wire = claim_event.encode();
        prop_assert_eq!(SignedEvent::decode(&claim_wire).unwrap(), claim_event);

        let mut log = ClaimLog::new();
        prop_assert_eq!(log.append(&bindings, &claim_wire).unwrap(), claim_id);
        // Duplicate ID is refused.
        prop_assert!(matches!(
            log.append(&bindings, &claim_wire),
            Err(ClaimError::DuplicateId(_))
        ));

        // Reply naming a mismatched subject is refused.
        let bad_reply_body = EventBody {
            event_id: reply_id,
            kind: EventKind::Reply,
            author: "alice".to_owned(),
            author_key: vk,
            subject: "other-subject".to_owned(),
            statement: statement.clone(),
            in_reply_to: Some(claim_id),
            issued_at: issued_at.saturating_add(1),
            policy_digest: [0x11; 32],
            expires_at: issued_at.saturating_add(3600),
        };
        let bad_reply = SignedEvent {
            signature: key.sign(&bad_reply_body.canonical_bytes()).to_bytes(),
            body: bad_reply_body,
        };
        prop_assert!(matches!(
            log.append(&bindings, &bad_reply.encode()),
            Err(ClaimError::SubjectMismatch { .. })
        ), "expected Err(SubjectMismatch)");

        // Reply naming the same subject is admitted, and every evidence item has zero reputation delta.
        let ok_reply_body = EventBody {
            event_id: reply_id,
            kind: EventKind::Reply,
            author: "alice".to_owned(),
            author_key: vk,
            subject: "peer-subject".to_owned(),
            statement,
            in_reply_to: Some(claim_id),
            issued_at: issued_at.saturating_add(2),
            policy_digest: [0x11; 32],
            expires_at: issued_at.saturating_add(3600),
        };
        let ok_reply = SignedEvent {
            signature: key.sign(&ok_reply_body.canonical_bytes()).to_bytes(),
            body: ok_reply_body,
        };
        prop_assert_eq!(log.append(&bindings, &ok_reply.encode()).unwrap(), reply_id);

        let mut count = 0usize;
        for ev in log.evidence() {
            count += 1;
            prop_assert!(!ev.alters_reputation_score());
            prop_assert_eq!(ev.reputation_delta(), 0);
        }
        prop_assert_eq!(count, 2);
    }
}
