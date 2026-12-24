//! Run 39 cross-module property-based tests for `federation::slices::b27_claim_log`,
//! `b28_takeover_response`, and `b29_receipt_contradiction` (Refs #4406).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeSet;

use ed25519_dalek::SigningKey;
use id_sync::federation::slices::b05_signer_binding::BindingRegistry;
use id_sync::federation::slices::b27_claim_log::{
    ClaimError, ClaimLog, EventBody, EventKind, MAX_STATEMENT_BYTES, SignedEvent, sign_event,
};
use id_sync::federation::slices::b28_takeover_response::{
    Declaration, IncidentKind, Refusal, TakeoverError, TakeoverResponder, Window,
};
use id_sync::federation::slices::b29_receipt_contradiction::{
    CommitmentBody, CommitmentError, RecipientSet, Verdict, evaluate_commitments, publish_finding,
    sign_commitment, verify_commitment,
};
use proptest::prelude::*;

fn signing_key(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    /// `b27_claim_log` enforces canonical encode/decode roundtrips, signer binding,
    /// reply subject matching, duplicate rejection, statement bounds, and
    /// zero-reputation-delta evidence invariants.
    #[test]
    fn b27_claim_log_sign_encode_decode_reply_and_evidence_invariants(
        author_seed in 1u8..=80,
        replier_seed in 81u8..=160,
        claim_id in prop::array::uniform32(any::<u8>()),
        reply_id in prop::array::uniform32(any::<u8>()),
        policy_digest in prop::array::uniform32(any::<u8>()),
        statement in prop::collection::vec(1u8..=126, 1..64),
        reply_stmt in prop::collection::vec(1u8..=126, 1..64),
        issued_at in 1_000u64..100_000,
        ttl in 10u64..10_000,
    ) {
        prop_assume!(claim_id != reply_id);

        let author_sk = signing_key(author_seed);
        let author_pk = author_sk.verifying_key().to_bytes();
        let replier_sk = signing_key(replier_seed);
        let replier_pk = replier_sk.verifying_key().to_bytes();

        let mut registry = BindingRegistry::new();
        registry.bind("srv-a", author_pk).expect("bind author");
        registry.bind("srv-b", replier_pk).expect("bind replier");

        let claim_body = EventBody {
            event_id: claim_id,
            kind: EventKind::Claim,
            author: "srv-a".to_owned(),
            author_key: author_pk,
            subject: "srv-b".to_owned(),
            in_reply_to: None,
            statement,
            issued_at,
            policy_digest,
            expires_at: issued_at + ttl,
        };
        let signed_claim = sign_event(&claim_body, &author_sk);
        let wire = signed_claim.encode();
        prop_assert_eq!(SignedEvent::decode(&wire), Ok(signed_claim.clone()));

        let mut log = ClaimLog::new();
        prop_assert!(log.is_empty());
        prop_assert_eq!(log.append(&registry, &wire), Ok(claim_id));
        prop_assert_eq!(log.len(), 1);
        prop_assert_eq!(log.get(&claim_id), Some(&signed_claim));

        // Duplicate event id fails closed.
        prop_assert_eq!(log.append(&registry, &wire), Err(ClaimError::DuplicateId(claim_id)));

        // Reply naming a mismatched subject fails closed.
        let bad_reply = EventBody {
            event_id: reply_id,
            kind: EventKind::Reply,
            author: "srv-b".to_owned(),
            author_key: replier_pk,
            subject: "srv-other".to_owned(),
            in_reply_to: Some(claim_id),
            statement: reply_stmt.clone(),
            issued_at: issued_at + 1,
            policy_digest,
            expires_at: issued_at + ttl,
        };
        let bad_reply_wire = sign_event(&bad_reply, &replier_sk).encode();
        prop_assert_eq!(
            log.append(&registry, &bad_reply_wire),
            Err(ClaimError::SubjectMismatch {
                target_subject: "srv-b".to_owned(),
                reply_subject: "srv-other".to_owned(),
            })
        );

        // Matching reply succeeds and all evidence entries leave reputation untouched.
        let good_reply = EventBody {
            subject: "srv-b".to_owned(),
            ..bad_reply
        };
        let good_reply_wire = sign_event(&good_reply, &replier_sk).encode();
        prop_assert_eq!(log.append(&registry, &good_reply_wire), Ok(reply_id));
        prop_assert_eq!(log.len(), 2);

        for ev in log.evidence() {
            prop_assert!(!ev.alters_reputation_score());
            prop_assert_eq!(ev.reputation_delta(), 0);
        }

        // Oversized statement fails closed.
        let huge = EventBody {
            event_id: [0xEE; 32],
            statement: vec![b'x'; MAX_STATEMENT_BYTES + 1],
            ..claim_body
        };
        let huge_wire = sign_event(&huge, &author_sk).encode();
        prop_assert_eq!(
            log.append(&registry, &huge_wire),
            Err(ClaimError::StatementTooLarge {
                len: MAX_STATEMENT_BYTES + 1,
                max: MAX_STATEMENT_BYTES,
            })
        );
    }

    /// `b28_takeover_response` partitions admitted records into `Window::Prior`
    /// vs `Window::Suspect` blast radius, rejects `suspected_from > now`, and
    /// refuses new admissions after a `ServerTakeover` declaration.
    #[test]
    fn b28_takeover_responder_enroll_admit_declare_blast_radius_invariants(
        server_seed in 1u8..=100,
        obj_prior in prop::array::uniform32(any::<u8>()),
        obj_suspect in prop::array::uniform32(any::<u8>()),
        enroll_at in 100u64..1_000,
        prior_delta in 1u64..500,
        suspect_gap in 1u64..500,
        detect_gap in 1u64..500,
    ) {
        let key = signing_key(server_seed).verifying_key().to_bytes();
        let mut responder = TakeoverResponder::new();
        responder.enroll_server("srv-x", key, enroll_at).expect("enroll server");
        prop_assert_eq!(
            responder.enroll_server("srv-x", key, enroll_at + 1),
            Err(TakeoverError::DuplicateServer("srv-x".to_owned()))
        );

        let prior_at = enroll_at + prior_delta;
        let suspected_from = prior_at + suspect_gap;
        let suspect_at = suspected_from;
        let detected_at = suspected_from + detect_gap;

        responder
            .admit("rec-prior", obj_prior, key, "srv-x", prior_at, None, vec![1, 2, 3])
            .expect("admit prior");
        responder
            .admit("rec-suspect", obj_suspect, key, "srv-x", suspect_at, None, vec![4, 5, 6])
            .expect("admit suspect");

        // Suspected start after detection fails closed.
        prop_assert_eq!(
            responder.declare(
                Declaration {
                    incident_id: "inc-bad".to_owned(),
                    server: "srv-x".to_owned(),
                    kind: IncidentKind::ServerTakeover,
                    suspected_from: detected_at + 1,
                },
                detected_at,
            ),
            Err(TakeoverError::SuspicionAfterDetection)
        );

        let radius = responder
            .declare(
                Declaration {
                    incident_id: "inc-1".to_owned(),
                    server: "srv-x".to_owned(),
                    kind: IncidentKind::ServerTakeover,
                    suspected_from,
                },
                detected_at,
            )
            .expect("declare takeover");

        prop_assert_eq!(
            radius.in_window(Window::Prior),
            BTreeSet::from(["rec-prior".to_owned()])
        );
        prop_assert_eq!(
            radius.in_window(Window::Suspect),
            BTreeSet::from(["rec-suspect".to_owned()])
        );

        // Post-takeover decisions refuse the peer/key.
        let decision = responder.decision(&key, "srv-x", detected_at);
        prop_assert!(matches!(
            decision,
            Err(Refusal::DisabledPeer | Refusal::RevokedKey | Refusal::HostileLineage)
        ));
    }

    /// `b29_receipt_contradiction` computes order-independent `RecipientSet::Exact`
    /// roots, verifies commitment validity windows, detects conflicting recipient
    /// commitments for the same transfer, and publishes findings into `b27::ClaimLog`.
    #[test]
    fn b29_commitment_verify_contradiction_and_b27_publish_invariants(
        signer_seed in 1u8..=60,
        auditor_seed in 61u8..=120,
        rec_a_seed in 121u8..=150,
        rec_b_seed in 151u8..=180,
        rec_c_seed in 181u8..=210,
        transfer_id in prop::array::uniform32(any::<u8>()),
        payload_digest in prop::array::uniform32(any::<u8>()),
        policy_digest in prop::array::uniform32(any::<u8>()),
        authorization in prop::array::uniform32(any::<u8>()),
        retention_policy in prop::array::uniform32(any::<u8>()),
        event_id in prop::array::uniform32(any::<u8>()),
        valid_from in 1_000u64..10_000,
        window in 10u64..1_000,
    ) {
        let signer_sk = signing_key(signer_seed);
        let signer_pk = signer_sk.verifying_key().to_bytes();
        let auditor_sk = signing_key(auditor_seed);
        let auditor_pk = auditor_sk.verifying_key().to_bytes();

        let rec_a = signing_key(rec_a_seed).verifying_key().to_bytes();
        let rec_b = signing_key(rec_b_seed).verifying_key().to_bytes();
        let rec_c = signing_key(rec_c_seed).verifying_key().to_bytes();

        // RecipientSet::Exact root is order-independent.
        let set_ab = RecipientSet::Exact(vec![rec_a, rec_b]);
        let set_ba = RecipientSet::Exact(vec![rec_b, rec_a]);
        prop_assert_eq!(set_ab.root(), set_ba.root());
        prop_assert!(set_ab.contains(&rec_a));
        prop_assert!(!set_ab.contains(&rec_c));

        let mut registry = BindingRegistry::new();
        registry.bind("srv-signer", signer_pk).expect("bind signer");
        registry.bind("srv-auditor", auditor_pk).expect("bind auditor");

        let valid_until = valid_from + window;
        let body1 = CommitmentBody {
            transfer_id,
            payload_digest,
            recipients: set_ab,
            scope: "scope-1".to_owned(),
            policy_digest,
            authorization,
            issued_at: valid_from,
            valid_from,
            valid_until,
            retention_policy,
            retention_expires: valid_until + 600,
            signer: "srv-signer".to_owned(),
            signer_key: signer_pk,
        };
        let signed1 = sign_commitment(&body1, &signer_sk);

        prop_assert_eq!(
            verify_commitment(&registry, &signed1, valid_from - 1).err(),
            Some(CommitmentError::NotYetValid)
        );
        prop_assert_eq!(
            verify_commitment(&registry, &signed1, valid_until + 1).err(),
            Some(CommitmentError::Expired)
        );

        let v1 = verify_commitment(&registry, &signed1, valid_from).expect("v1 valid");

        // Second commitment for the same transfer with a different recipient set.
        let body2 = CommitmentBody {
            recipients: RecipientSet::Exact(vec![rec_a, rec_c]),
            ..body1
        };
        let signed2 = sign_commitment(&body2, &signer_sk);
        let v2 = verify_commitment(&registry, &signed2, valid_from).expect("v2 valid");

        let (verdict, finding_opt) = evaluate_commitments(&v1, &v2);
        prop_assert!(matches!(verdict, Verdict::Contradiction(_)));
        let finding = finding_opt.expect("contradiction finding produced");
        prop_assert!(finding.is_live(valid_from));

        let mut log = ClaimLog::new();
        let published = publish_finding(
            &mut log,
            &registry,
            &finding,
            event_id,
            "srv-auditor",
            &auditor_sk,
            valid_from + 1,
        );
        prop_assert_eq!(published, Ok(event_id));
        prop_assert_eq!(log.len(), 1);
    }
}
