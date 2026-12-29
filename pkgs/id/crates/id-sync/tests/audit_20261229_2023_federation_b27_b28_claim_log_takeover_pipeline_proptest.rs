//! Cross-module property-based tests for the `id-sync` federation B27/B28
//! claim-log evidence and takeover blast-radius response pipeline
//! (`b05_signer_binding` + `b27_claim_log` + `b28_takeover_response`).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeSet;

use ed25519_dalek::{Signer, SigningKey};
use id_sync::federation::slices::b02_key_revocation::RevalidationEvidence;
use id_sync::federation::slices::b05_signer_binding::BindingRegistry;
use id_sync::federation::slices::b27_claim_log::{
    ClaimError, ClaimLog, EventBody, EventKind, SignedEvent, sign_event,
};
use id_sync::federation::slices::b28_takeover_response::{
    Cause, Declaration, IncidentKind, Refusal, TakeoverResponder, Window,
};
use proptest::prelude::*;

fn key_from_seed(seed: u8) -> SigningKey {
    let mut bytes = [0u8; 32];
    bytes.fill(seed.wrapping_add(109));
    bytes[0] = seed;
    bytes[31] = seed.wrapping_mul(43).wrapping_add(17);
    SigningKey::from_bytes(&bytes)
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(40))]

    #[test]
    fn prop_claim_log_roundtrip_reply_chain_and_zero_reputation_mutation(
        accuser_seed in 1u8..=40u8,
        subject_seed in 41u8..=80u8,
        claim_id in any::<[u8; 32]>(),
        reply_id in any::<[u8; 32]>(),
        policy_digest in any::<[u8; 32]>(),
        stmt in prop::collection::vec(any::<u8>(), 1..=128),
        reply_stmt in prop::collection::vec(any::<u8>(), 1..=128),
    ) {
        prop_assume!(claim_id != reply_id);
        let accuser_key = key_from_seed(accuser_seed);
        let subject_key = key_from_seed(subject_seed);

        let mut bindings = BindingRegistry::new();
        bindings
            .bind("accuser", accuser_key.verifying_key().to_bytes())
            .expect("bind accuser");
        bindings
            .bind("server-x", subject_key.verifying_key().to_bytes())
            .expect("bind server-x");

        let claim_body = EventBody {
            event_id: claim_id,
            kind: EventKind::Claim,
            author: "accuser".to_owned(),
            author_key: accuser_key.verifying_key().to_bytes(),
            subject: "server-x".to_owned(),
            in_reply_to: None,
            statement: stmt,
            issued_at: 1_000,
            policy_digest,
            expires_at: 5_000,
        };
        let signed_claim = sign_event(&claim_body, &accuser_key);
        let claim_wire = signed_claim.encode();
        prop_assert_eq!(SignedEvent::decode(&claim_wire).expect("decode claim"), signed_claim);

        let mut log = ClaimLog::new();
        let appended_claim = log.append(&bindings, &claim_wire).expect("append claim");
        prop_assert_eq!(appended_claim, claim_id);
        prop_assert!(log.contains(&claim_id));
        prop_assert_eq!(log.count_for_subject("server-x"), 1);

        // Appending a reply referencing the claim succeeds and is indexed under replies_to.
        let reply_body = EventBody {
            event_id: reply_id,
            kind: EventKind::Reply,
            author: "server-x".to_owned(),
            author_key: subject_key.verifying_key().to_bytes(),
            subject: "server-x".to_owned(),
            in_reply_to: Some(claim_id),
            statement: reply_stmt,
            issued_at: 1_010,
            policy_digest,
            expires_at: 5_000,
        };
        let signed_reply = sign_event(&reply_body, &subject_key);
        let reply_wire = signed_reply.encode();
        log.append(&bindings, &reply_wire).expect("append reply");

        prop_assert_eq!(log.len(), 2);
        prop_assert_eq!(log.replies_to(&claim_id).len(), 1);
        prop_assert_eq!(log.count_for_subject("server-x"), 2);

        // Every evidence entry carries zero reputation-score mutation.
        for ev in log.evidence() {
            prop_assert!(!ev.alters_reputation_score());
            prop_assert_eq!(ev.reputation_delta(), 0);
        }

        // Empty statement is rejected before storage.
        let empty_body = EventBody {
            event_id: [99u8; 32],
            statement: Vec::new(),
            ..claim_body
        };
        let empty_wire = sign_event(&empty_body, &accuser_key).encode();
        prop_assert_eq!(log.append(&bindings, &empty_wire), Err(ClaimError::EmptyStatement));
    }

    #[test]
    fn prop_takeover_responder_blast_radius_quarantine_and_reattestation(
        k1_seed in 1u8..=40u8,
        k2_seed in 41u8..=80u8,
        honest_seed in 81u8..=120u8,
        obj_id in any::<[u8; 32]>(),
        payload in prop::collection::vec(any::<u8>(), 1..=64),
        is_hostile in any::<bool>(),
    ) {
        let k1 = key_from_seed(k1_seed);
        let k2 = key_from_seed(k2_seed);
        let honest = key_from_seed(honest_seed);
        let pk1 = k1.verifying_key().to_bytes();
        let pk2 = k2.verifying_key().to_bytes();
        let pk_honest = honest.verifying_key().to_bytes();

        let mut resp = TakeoverResponder::new();
        resp.enroll_server("srv-1", pk1, 100).expect("enroll srv-1");
        resp.enroll_server("srv-honest", pk_honest, 100).expect("enroll srv-honest");
        prop_assert_eq!(resp.server_count(), 2);
        prop_assert!(resp.is_server_enrolled("srv-1"));

        resp.rotate("srv-1", pk2, 200, 50).expect("rotate srv-1");

        // Admit one record before suspected_from (t=150) and one during suspected window (t=220).
        resp.admit("rec-early", obj_id, pk1, "srv-1", 150, Some(150), payload.clone())
            .expect("admit early");
        resp.admit("rec-late", obj_id, pk1, "srv-1", 220, Some(220), payload.clone())
            .expect("admit late");

        let kind = if is_hostile {
            IncidentKind::ServerTakeover
        } else {
            let mut leaked = BTreeSet::new();
            leaked.insert(pk1);
            IncidentKind::KeyCompromise { keys: leaked }
        };

        let blast = resp
            .declare(
                Declaration {
                    incident_id: "inc-1".to_owned(),
                    server: "srv-1".to_owned(),
                    kind,
                    suspected_from: 200,
                },
                300,
            )
            .expect("declare incident");

        prop_assert_eq!(resp.incident_count(), 1);
        prop_assert_eq!(resp.hostile_incident_count(), usize::from(is_hostile));
        let inc = resp.incident("inc-1").expect("incident stored");
        prop_assert_eq!(inc.cause.server_hostile(), is_hostile);
        prop_assert_eq!(inc.cause == Cause::ServerTakeover, is_hostile);

        // The late record falls inside the suspected window; blast radius is non-empty.
        prop_assert!(!blast.is_empty());
        prop_assert!(blast.in_window(Window::Suspect).contains("rec-late"));

        // Further admission from pk1 is denied; honest server stays allowed.
        prop_assert!(matches!(
            resp.decision(&pk1, "srv-1", 310),
            Err(Refusal::RevokedKey | Refusal::DisabledPeer)
        ));
        prop_assert!(resp.decision(&pk_honest, "srv-honest", 310).is_ok());

        // Re-attesting rec-late with the unrevoked honest key clears its quarantine.
        let sig_honest = honest.sign(&payload).to_bytes();
        prop_assert!(
            resp.revalidate(
                "rec-late",
                &RevalidationEvidence::Reattested {
                    key: pk_honest,
                    signature: sig_honest,
                },
                310,
            )
            .is_ok()
        );
    }
}
