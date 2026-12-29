//! Cross-module property-based tests for federation slices `b15_peer_priority`,
//! `b27_claim_log`, and `b29_receipt_contradiction` (run 20261223-162025).
//!
//! Verifies B15 deterministic priority planning, local-first search enforcement,
//! and deduplicated outcome accounting; B27 signed claim/reply encode/decode
//! round-trips, bound-signer checks, and zero-reputation-delta evidence; and
//! B29 exact recipient-set canonical roots, validity-window enforcement, and
//! tamper fail-closed commitment verification.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::{BTreeMap, BTreeSet};

use ed25519_dalek::SigningKey;
use id_sync::federation::slices::b05_signer_binding::BindingRegistry;
use id_sync::federation::slices::b15_peer_priority::{
    Answer, Next, RemoteEntry, RoutingAdvice, Search, SearchError, SkipReason, Source, StopReason,
    plan,
};
use id_sync::federation::slices::b20_request_identity::RequestId;
use id_sync::federation::slices::b27_claim_log::{
    CLAIM_DOMAIN, ClaimError, ClaimLog, EventBody, EventKind, MAX_STATEMENT_BYTES, SignedEvent,
    sign_event,
};
use id_sync::federation::slices::b29_receipt_contradiction::{
    COMMITMENT_DOMAIN, CommitmentBody, CommitmentError, MAX_RECIPIENTS, RecipientSet,
    sign_commitment, verify_commitment,
};
use id_sync::federation::slices::b31_peer_classes::{Operation, PeerClass, PeerPolicy};
use proptest::prelude::*;

fn make_policy(peer_id: &str, class: PeerClass, valid_from: u64, expires_at: u64) -> PeerPolicy {
    let mut operations = BTreeSet::new();
    operations.insert(Operation::AcceptData);
    operations.insert(Operation::SendData);
    PeerPolicy {
        peer_id: peer_id.to_owned(),
        class,
        operations,
        relay_granted: false,
        scope: "sync".to_owned(),
        policy_version: 1,
        valid_from: Some(valid_from),
        expires_at: Some(expires_at),
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    #[test]
    fn prop_b15_plan_ordering_skip_reasons_and_local_first_search(
        priorities in prop::collection::vec(0_u32..50, 1..8),
        req_bytes in any::<[u8; 32]>(),
        down_first in any::<bool>(),
        local_hit in any::<bool>(),
    ) {
        let now = 500_u64;
        let mut remotes = Vec::new();
        let mut policies = BTreeMap::new();
        let mut disabled = BTreeSet::new();

        for (i, prio) in priorities.iter().enumerate() {
            let pid = format!("peer-{i}");
            remotes.push(RemoteEntry {
                peer_id: pid.clone(),
                priority: *prio,
            });
            policies.insert(pid.clone(), make_policy(&pid, PeerClass::AcceptSignedFrom, 100, 1_000));
        }
        // Add a disabled peer, a send-only peer, and a duplicate entry.
        remotes.push(RemoteEntry {
            peer_id: "peer-disabled".to_owned(),
            priority: 0,
        });
        policies.insert(
            "peer-disabled".to_owned(),
            make_policy("peer-disabled", PeerClass::FullyTrusted, 100, 1_000),
        );
        disabled.insert("peer-disabled".to_owned());

        remotes.push(RemoteEntry {
            peer_id: "peer-sendonly".to_owned(),
            priority: 0,
        });
        policies.insert(
            "peer-sendonly".to_owned(),
            make_policy("peer-sendonly", PeerClass::SendOnly, 100, 1_000),
        );

        remotes.push(RemoteEntry {
            peer_id: "peer-0".to_owned(),
            priority: 0,
        });

        let mut down = BTreeSet::new();
        if down_first {
            down.insert("peer-0".to_owned());
        }
        let advice = RoutingAdvice { down };

        let p1 = plan(RequestId(req_bytes), &remotes, &policies, &disabled, Some(&advice), now);
        let p2 = plan(RequestId(req_bytes), &remotes, &policies, &disabled, Some(&advice), now);
        prop_assert_eq!(&p1, &p2);
        prop_assert_eq!(p1.order.len(), priorities.len());

        // Verify skipped reasons are present and non-eligible peers never enter order.
        prop_assert!(!p1.order.contains(&"peer-disabled".to_owned()));
        prop_assert!(!p1.order.contains(&"peer-sendonly".to_owned()));
        prop_assert!(p1.skipped.iter().any(|(id, r)| id == "peer-disabled" && *r == SkipReason::Disabled));
        prop_assert!(p1.skipped.iter().any(|(id, r)| id == "peer-sendonly" && *r == SkipReason::ClassForbidsQuery));
        prop_assert!(p1.skipped.iter().any(|(id, r)| id == "peer-0" && *r == SkipReason::DuplicateEntry));

        // Search must refuse next() before local store answers.
        let mut search = Search::new(p1.clone(), 2, true, now + 100);
        prop_assert_eq!(search.next(now), Err(SearchError::LocalNotFirst));

        let shared_result = [0x42_u8; 32];
        let local_ans = if local_hit {
            Answer::Found([shared_result].into_iter().collect())
        } else {
            Answer::NotFound
        };
        prop_assert!(search.record_local(local_ans).is_ok());
        prop_assert_eq!(search.record_local(Answer::NotFound), Err(SearchError::LocalAlreadyAnswered));

        let mut asked = Vec::new();
        loop {
            match search.next(now).unwrap() {
                Next::Ask(peer) => {
                    asked.push(peer.clone());
                    prop_assert!(search.record_remote(&peer, Answer::Found([shared_result].into_iter().collect())).is_ok());
                }
                Next::Stop(reason) => {
                    prop_assert_eq!(reason, StopReason::Exhausted);
                    break;
                }
            }
        }
        prop_assert_eq!(asked, p1.order);
        let outcome = search.outcome();
        prop_assert_eq!(outcome.results.len(), 1);
        if local_hit {
            prop_assert!(outcome.results[&shared_result].contains(&Source::Local));
        }
    }

    #[test]
    fn prop_b27_claim_log_roundtrip_reply_linkage_and_zero_reputation_delta(
        alice_seed in any::<[u8; 32]>(),
        bob_seed in any::<[u8; 32]>(),
        claim_id in any::<[u8; 32]>(),
        reply_id in any::<[u8; 32]>(),
        stmt in prop::collection::vec(any::<u8>(), 1..128),
        reply_stmt in prop::collection::vec(any::<u8>(), 1..128),
    ) {
        prop_assume!(claim_id != reply_id);
        prop_assert_eq!(CLAIM_DOMAIN, b"id-sync/b27-claim/v1");

        let alice_sk = SigningKey::from_bytes(&alice_seed);
        let bob_sk = SigningKey::from_bytes(&bob_seed);
        let alice_vk = alice_sk.verifying_key().to_bytes();
        let bob_vk = bob_sk.verifying_key().to_bytes();
        prop_assume!(alice_vk != bob_vk);

        let mut registry = BindingRegistry::new();
        registry.bind("alice", alice_vk).unwrap();
        registry.bind("bob", bob_vk).unwrap();

        let claim_body = EventBody {
            event_id: claim_id,
            kind: EventKind::Claim,
            author: "alice".to_owned(),
            author_key: alice_vk,
            subject: "bob".to_owned(),
            in_reply_to: None,
            statement: stmt,
            issued_at: 1_000,
            policy_digest: [0x11_u8; 32],
            expires_at: 2_000,
        };
        let signed_claim = sign_event(&claim_body, &alice_sk);
        let wire_claim = signed_claim.encode();
        prop_assert_eq!(SignedEvent::decode(&wire_claim).unwrap(), signed_claim);

        let mut log = ClaimLog::new();
        prop_assert_eq!(log.append(&registry, &wire_claim).unwrap(), claim_id);
        // Duplicate event id must be rejected.
        prop_assert_eq!(log.append(&registry, &wire_claim), Err(ClaimError::DuplicateId(claim_id)));

        // Reply with mismatched subject must be rejected.
        let bad_reply_body = EventBody {
            event_id: reply_id,
            kind: EventKind::Reply,
            author: "bob".to_owned(),
            author_key: bob_vk,
            subject: "carol".to_owned(),
            in_reply_to: Some(claim_id),
            statement: reply_stmt.clone(),
            issued_at: 1_010,
            policy_digest: [0x11_u8; 32],
            expires_at: 2_000,
        };
        let bad_reply = sign_event(&bad_reply_body, &bob_sk);
        prop_assert!(matches!(
            log.append(&registry, &bad_reply.encode()),
            Err(ClaimError::SubjectMismatch { .. })
        ), "expected Err(SubjectMismatch)");

        // Valid reply with matching subject succeeds.
        let good_reply_body = EventBody {
            subject: "bob".to_owned(),
            ..bad_reply_body
        };
        let good_reply = sign_event(&good_reply_body, &bob_sk);
        prop_assert_eq!(log.append(&registry, &good_reply.encode()).unwrap(), reply_id);
        prop_assert_eq!(log.len(), 2);

        // Oversized statement fails closed.
        let big_body = EventBody {
            event_id: [0xFF_u8; 32],
            statement: vec![0xAA_u8; MAX_STATEMENT_BYTES + 1],
            ..claim_body
        };
        let big_signed = sign_event(&big_body, &alice_sk);
        prop_assert!(matches!(
            log.append(&registry, &big_signed.encode()),
            Err(ClaimError::StatementTooLarge { .. })
        ), "expected Err(StatementTooLarge)");

        // B27 evidence never directly alters reputation scores.
        for ev in log.evidence() {
            prop_assert!(!ev.alters_reputation_score());
            prop_assert_eq!(ev.reputation_delta(), 0);
        }
    }

    #[test]
    fn prop_b29_commitment_canonical_root_window_and_tamper_fail_closed(
        signer_seed in any::<[u8; 32]>(),
        recipients in prop::collection::vec(any::<[u8; 32]>(), 1..12),
        transfer_id in any::<[u8; 32]>(),
        payload_digest in any::<[u8; 32]>(),
        valid_from in 100_u64..1_000,
        span in 10_u64..500,
    ) {
        prop_assert_eq!(COMMITMENT_DOMAIN, b"id-sync/b29-commitment/v1");
        prop_assert!(recipients.len() <= MAX_RECIPIENTS);

        let sk = SigningKey::from_bytes(&signer_seed);
        let vk = sk.verifying_key().to_bytes();
        let mut registry = BindingRegistry::new();
        registry.bind("hub-1", vk).unwrap();

        let mut rev_recipients = recipients.clone();
        rev_recipients.reverse();
        let set_fwd = RecipientSet::Exact(recipients.clone());
        let set_rev = RecipientSet::Exact(rev_recipients);
        prop_assert_eq!(set_fwd.root(), set_rev.root());
        for k in &recipients {
            prop_assert!(set_fwd.contains(k));
        }

        let valid_until = valid_from + span;
        let body = CommitmentBody {
            transfer_id,
            payload_digest,
            recipients: set_fwd,
            scope: "sync".to_owned(),
            policy_digest: [0x22_u8; 32],
            authorization: [0x33_u8; 32],
            issued_at: valid_from,
            valid_from,
            valid_until,
            retention_policy: [0x44_u8; 32],
            retention_expires: valid_until + 600,
            signer: "hub-1".to_owned(),
            signer_key: vk,
        };
        let signed = sign_commitment(&body, &sk);

        prop_assert!(verify_commitment(&registry, &signed, valid_from).is_ok());
        prop_assert_eq!(
            verify_commitment(&registry, &signed, valid_from - 1).unwrap_err(),
            CommitmentError::NotYetValid
        );
        prop_assert_eq!(
            verify_commitment(&registry, &signed, valid_until + 1).unwrap_err(),
            CommitmentError::Expired
        );

        let mut tampered = signed.clone();
        tampered.signature[0] ^= 0x01;
        prop_assert_eq!(
            verify_commitment(&registry, &tampered, valid_from).unwrap_err(),
            CommitmentError::BadSignature
        );
    }
}
