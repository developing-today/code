//! Property-based tests for federation slices B21 (`b21_result_dedup`),
//! B27 (`b27_claim_log`), and B28 (`b28_takeover_response`).
//!
//! Refs #4406, #20785.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, missing_docs)]

#[path = "../src/federation/slices/b01_key_lifecycle.rs"]
#[allow(dead_code)]
mod b01_key_lifecycle;

#[path = "../src/federation/slices/b02_key_revocation.rs"]
#[allow(dead_code)]
mod b02_key_revocation;

#[path = "../src/federation/slices/b05_signer_binding.rs"]
#[allow(dead_code)]
mod b05_signer_binding;

#[path = "../src/federation/slices/b21_result_dedup.rs"]
#[allow(dead_code)]
mod b21_result_dedup;

#[path = "../src/federation/slices/b27_claim_log.rs"]
#[allow(dead_code)]
mod b27_claim_log;

#[path = "../src/federation/slices/b28_takeover_response.rs"]
#[allow(dead_code)]
mod b28_takeover_response;

use std::collections::BTreeSet;

use b02_key_revocation::RevalidationEvidence;
use b05_signer_binding::BindingRegistry;
use b21_result_dedup::{
    DedupError, Registration, RequestCoordinator, ResultSet, ShortCircuit, reauthorize,
};
use b27_claim_log::{
    ClaimError, ClaimLog, EventBody, EventKind, MAX_STATEMENT_BYTES, SignedEvent, sign_event,
};
use b28_takeover_response::{
    Cause, Declaration, IncidentKind, Refusal, TakeoverError, TakeoverResponder, Window,
};
use ed25519_dalek::{Signer, SigningKey};
use proptest::prelude::*;

proptest! {
    #[test]
    fn b21_result_set_order_independence_and_conflict_refusal(
        result_id in any::<[u8; 32]>(),
        body_a in any::<[u8; 32]>(),
        body_b in any::<[u8; 32]>(),
        peer_a in any::<[u8; 32]>(),
        peer_b in any::<[u8; 32]>(),
        proof_a in prop::collection::vec(any::<u8>(), 0..32),
        proof_b in prop::collection::vec(any::<u8>(), 0..32),
    ) {
        prop_assume!(peer_a != peer_b);
        prop_assume!(body_a != body_b);

        let mut set_ab = ResultSet::new();
        prop_assert_eq!(set_ab.register(result_id, body_a, peer_a, proof_a.clone()), Registration::New);
        prop_assert_eq!(set_ab.register(result_id, body_a, peer_b, proof_b.clone()), Registration::Merged);

        let mut set_ba = ResultSet::new();
        prop_assert_eq!(set_ba.register(result_id, body_a, peer_b, proof_b), Registration::New);
        prop_assert_eq!(set_ba.register(result_id, body_a, peer_a, proof_a), Registration::Merged);

        prop_assert_eq!(set_ab.digest(), set_ba.digest());
        prop_assert_eq!(set_ab.len(), 1);
        let entry = set_ab.get(&result_id).expect("entry present");
        prop_assert_eq!(entry.provenance.len(), 2);

        let before = set_ab.digest();
        prop_assert_eq!(
            set_ab.register(result_id, body_b, peer_a, vec![0xFF]),
            Registration::ConflictingBody
        );
        prop_assert_eq!(set_ab.digest(), before);
    }

    #[test]
    fn b21_coordinator_lifecycle_eviction_and_reauthorization(
        req_id in any::<[u8; 32]>(),
        res_id in any::<[u8; 32]>(),
        other_res_id in any::<[u8; 32]>(),
        result_id in any::<[u8; 32]>(),
        body_digest in any::<[u8; 32]>(),
        responder in any::<[u8; 32]>(),
        now in 100u64..10_000,
        ttl in 10u64..1_000,
    ) {
        prop_assume!(res_id != other_res_id);
        let expires_at = now + ttl;
        let mut coord = RequestCoordinator::new(4);

        prop_assert_eq!(
            coord.observe(req_id, res_id, expires_at, now),
            ShortCircuit::NewWork { reservation: res_id }
        );
        prop_assert_eq!(
            coord.observe(req_id, other_res_id, expires_at, now + 1),
            ShortCircuit::Attached { reservation: res_id, attachments: 1 }
        );

        let mut results = ResultSet::new();
        results.register(result_id, body_digest, responder, vec![1, 2, 3]);

        prop_assert_eq!(
            coord.complete(req_id, other_res_id, results.clone()),
            Err(DedupError::ReservationMismatch)
        );
        prop_assert_eq!(coord.complete(req_id, res_id, results.clone()), Ok(()));

        let cached = coord.observe(req_id, other_res_id, expires_at, now + 2);
        prop_assert!(matches!(cached, ShortCircuit::Cached { .. }), "expected Cached");
        prop_assert!(reauthorize(&results, |p| *p == responder));
        prop_assert!(!reauthorize(&results, |p| *p != responder));
        prop_assert_eq!(
            cached.reauthorized(|p| *p != responder),
            ShortCircuit::ReauthorizationDenied
        );

        prop_assert!(coord.evict_results(&req_id, now + 3));
        prop_assert_eq!(
            coord.observe(req_id, other_res_id, expires_at, now + 4),
            ShortCircuit::ResultEvicted { reservation: res_id }
        );
        prop_assert_eq!(
            coord.observe(req_id, other_res_id, expires_at, expires_at),
            ShortCircuit::Expired
        );
    }

    #[test]
    fn b27_signed_claim_reply_roundtrip_and_zero_reputation_delta(
        claimant_seed in any::<[u8; 32]>(),
        subject_seed in any::<[u8; 32]>(),
        claim_id in any::<[u8; 32]>(),
        reply_id in any::<[u8; 32]>(),
        policy_digest in any::<[u8; 32]>(),
        claim_stmt in prop::collection::vec(any::<u8>(), 1..128),
        reply_stmt in prop::collection::vec(any::<u8>(), 1..128),
        issued_at in 10u64..100_000,
    ) {
        prop_assume!(claim_id != reply_id);
        let claimant_key = SigningKey::from_bytes(&claimant_seed);
        let subject_key = SigningKey::from_bytes(&subject_seed);
        let claimant_vk = claimant_key.verifying_key().to_bytes();
        let subject_vk = subject_key.verifying_key().to_bytes();
        prop_assume!(claimant_vk != subject_vk);

        let mut registry = BindingRegistry::new();
        registry.bind("server-alpha", claimant_vk).unwrap();
        registry.bind("server-beta", subject_vk).unwrap();

        let claim_body = EventBody {
            event_id: claim_id,
            kind: EventKind::Claim,
            author: "server-alpha".to_owned(),
            author_key: claimant_vk,
            subject: "server-beta".to_owned(),
            in_reply_to: None,
            statement: claim_stmt,
            issued_at,
            policy_digest,
            expires_at: issued_at + 3600,
        };
        let signed_claim = sign_event(&claim_body, &claimant_key);
        let wire_claim = signed_claim.encode();
        prop_assert_eq!(SignedEvent::decode(&wire_claim).unwrap(), signed_claim);

        let mut log = ClaimLog::new();
        prop_assert_eq!(log.append(&registry, &wire_claim), Ok(claim_id));
        prop_assert_eq!(log.append(&registry, &wire_claim), Err(ClaimError::DuplicateId(claim_id)));

        let bad_reply = sign_event(
            &EventBody {
                event_id: reply_id,
                kind: EventKind::Reply,
                author: "server-beta".to_owned(),
                author_key: subject_vk,
                subject: "server-gamma".to_owned(),
                in_reply_to: Some(claim_id),
                statement: reply_stmt.clone(),
                issued_at: issued_at + 1,
                policy_digest,
                expires_at: issued_at + 3600,
            },
            &subject_key,
        );
        prop_assert!(matches!(
            log.append(&registry, &bad_reply.encode()),
            Err(ClaimError::SubjectMismatch { .. })
        ), "expected Err(SubjectMismatch)");

        let good_reply = sign_event(
            &EventBody {
                event_id: reply_id,
                kind: EventKind::Reply,
                author: "server-beta".to_owned(),
                author_key: subject_vk,
                subject: "server-beta".to_owned(),
                in_reply_to: Some(claim_id),
                statement: reply_stmt,
                issued_at: issued_at + 2,
                policy_digest,
                expires_at: issued_at + 3600,
            },
            &subject_key,
        );
        prop_assert_eq!(log.append(&registry, &good_reply.encode()), Ok(reply_id));
        prop_assert_eq!(log.len(), 2);

        for ev in log.evidence() {
            prop_assert!(!ev.alters_reputation_score());
            prop_assert_eq!(ev.reputation_delta(), 0);
        }
    }

    #[test]
    fn b27_rejects_oversized_statement(
        seed in any::<[u8; 32]>(),
        event_id in any::<[u8; 32]>(),
        extra in 1usize..64,
    ) {
        let key = SigningKey::from_bytes(&seed);
        let vk = key.verifying_key().to_bytes();
        let mut registry = BindingRegistry::new();
        registry.bind("server-alpha", vk).unwrap();

        let body = EventBody {
            event_id,
            kind: EventKind::Claim,
            author: "server-alpha".to_owned(),
            author_key: vk,
            subject: "server-beta".to_owned(),
            in_reply_to: None,
            statement: vec![b'x'; MAX_STATEMENT_BYTES + extra],
            issued_at: 100,
            policy_digest: [0x11; 32],
            expires_at: 500,
        };
        let signed = sign_event(&body, &key);
        let mut log = ClaimLog::new();
        prop_assert_eq!(
            log.append(&registry, &signed.encode()),
            Err(ClaimError::StatementTooLarge {
                len: MAX_STATEMENT_BYTES + extra,
                max: MAX_STATEMENT_BYTES,
            })
        );
    }

    #[test]
    fn b28_takeover_and_undetermined_vs_key_compromise(
        k1_seed in any::<[u8; 32]>(),
        k2_seed in any::<[u8; 32]>(),
        obj_prior in any::<[u8; 32]>(),
        obj_suspect in any::<[u8; 32]>(),
        claimed_prior in any::<u64>(),
        claimed_suspect in any::<u64>(),
        is_undetermined in any::<bool>(),
    ) {
        let sk1 = SigningKey::from_bytes(&k1_seed);
        let sk2 = SigningKey::from_bytes(&k2_seed);
        let vk1 = sk1.verifying_key().to_bytes();
        let vk2 = sk2.verifying_key().to_bytes();
        prop_assume!(vk1 != vk2);

        // 1. KeyCompromise leaves server enabled and partitions blast radius strictly by admitted_at
        let mut comp = TakeoverResponder::new();
        comp.enroll_server("srv-1", vk1, 10).unwrap();
        comp.rotate("srv-1", vk2, 20, 5).unwrap();
        comp.admit("rec-prior", obj_prior, vk1, "srv-1", 15, Some(claimed_prior), b"prior".to_vec()).unwrap();
        comp.admit("rec-suspect", obj_suspect, vk1, "srv-1", 30, Some(claimed_suspect), b"suspect".to_vec()).unwrap();

        let mut leaked = BTreeSet::new();
        leaked.insert(vk1);
        let radius = comp.declare(
            Declaration {
                incident_id: "inc-comp".to_owned(),
                server: "srv-1".to_owned(),
                kind: IncidentKind::KeyCompromise { keys: leaked },
                suspected_from: 25,
            },
            40,
        ).unwrap();

        prop_assert_eq!(radius.cause, Cause::KeyCompromise);
        prop_assert!(!radius.cause.server_hostile());
        prop_assert!(radius.in_window(Window::Prior).contains("rec-prior"));
        prop_assert!(radius.in_window(Window::Suspect).contains("rec-suspect"));
        prop_assert_eq!(comp.decision(&vk1, "srv-1", 40), Err(Refusal::RevokedKey));
        prop_assert_eq!(comp.decision(&vk2, "srv-1", 40), Ok(()));

        // 2. ServerTakeover and Undetermined both treat server as hostile and block lineage re-attestation
        let mut host = TakeoverResponder::new();
        host.enroll_server("srv-1", vk1, 10).unwrap();
        host.rotate("srv-1", vk2, 20, 5).unwrap();
        host.admit("rec-suspect", obj_suspect, vk1, "srv-1", 30, Some(claimed_suspect), b"suspect".to_vec()).unwrap();

        let kind = if is_undetermined {
            IncidentKind::Undetermined
        } else {
            IncidentKind::ServerTakeover
        };
        let t_radius = host.declare(
            Declaration {
                incident_id: "inc-hostile".to_owned(),
                server: "srv-1".to_owned(),
                kind,
                suspected_from: 25,
            },
            40,
        ).unwrap();

        prop_assert!(t_radius.cause.server_hostile());
        prop_assert!(host.incidents()[0].peer_disabled);
        prop_assert!(host.decision(&vk2, "srv-1", 40).is_err());

        let sig = sk2.sign(b"suspect").to_bytes();
        prop_assert_eq!(
            host.revalidate(
                "rec-suspect",
                &RevalidationEvidence::Reattested { key: vk2, signature: sig },
                45,
            ),
            Err(TakeoverError::AttestingKeyInHostileLineage)
        );
    }
}
