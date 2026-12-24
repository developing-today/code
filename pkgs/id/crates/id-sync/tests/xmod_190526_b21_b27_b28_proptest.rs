//! Property-based tests for `b21_result_dedup`, `b27_claim_log`, and
//! `b28_takeover_response`.
//!
//! Producer batch `20261222-190526` (Rank 2).

#![expect(clippy::expect_used)]

use std::collections::BTreeSet;

use ed25519_dalek::SigningKey;
use proptest::prelude::*;

use id_sync::federation::slices::b05_signer_binding::BindingRegistry;
use id_sync::federation::slices::b21_result_dedup::{
    DedupError, Registration, RequestCoordinator, ResultSet, ShortCircuit, reauthorize,
};
use id_sync::federation::slices::b27_claim_log::{
    ClaimError, ClaimLog, EventBody, EventKind, MAX_STATEMENT_BYTES, SignedEvent, sign_event,
};
use id_sync::federation::slices::b28_takeover_response::{
    Cause, Declaration, IncidentKind, Refusal, TakeoverResponder, Window,
};

fn key_strategy() -> impl Strategy<Value = [u8; 32]> {
    prop::array::uniform32(any::<u8>())
}

proptest! {
    #[test]
    fn b21_result_set_order_independence_conflict_and_reauth(
        items in prop::collection::vec(
            (key_strategy(), key_strategy(), key_strategy(), prop::collection::vec(any::<u8>(), 0..24)),
            1..8
        ),
        alt_body in key_strategy(),
        extra_responder in key_strategy(),
    ) {
        // Deduplicate by result_id for clean order-independence comparison.
        let mut seen = BTreeSet::new();
        let unique: Vec<_> = items
            .into_iter()
            .filter(|(rid, _, _, _)| seen.insert(*rid))
            .collect();

        let mut fwd = ResultSet::new();
        for (rid, body, resp, proof) in &unique {
            prop_assert_eq!(
                fwd.register(*rid, *body, *resp, proof.clone()),
                Registration::New
            );
        }

        let mut rev = ResultSet::new();
        for (rid, body, resp, proof) in unique.iter().rev() {
            prop_assert_eq!(
                rev.register(*rid, *body, *resp, proof.clone()),
                Registration::New
            );
        }

        prop_assert_eq!(fwd.len(), rev.len());
        prop_assert_eq!(fwd.digest(), rev.digest());

        // Re-registering same body merges; different body conflicts without mutating body_digest.
        let (first_id, first_body, first_resp, first_proof) = &unique[0];
        prop_assert_eq!(
            fwd.register(*first_id, *first_body, extra_responder, first_proof.clone()),
            Registration::Merged
        );
        if alt_body != *first_body {
            prop_assert_eq!(
                fwd.register(*first_id, alt_body, extra_responder, Vec::new()),
                Registration::ConflictingBody
            );
            prop_assert_eq!(fwd.get(first_id).map(|e| e.body_digest), Some(*first_body));
        }

        // Reauthorization rejects when any provenance responder is denied.
        prop_assert!(reauthorize(&fwd, |_| true));
        prop_assert!(!reauthorize(&fwd, |peer| peer != first_resp));
    }

    #[test]
    fn b21_coordinator_lifecycle_eviction_and_reauthorize(
        req_id in key_strategy(),
        req_id_2 in key_strategy(),
        res_a in key_strategy(),
        res_b in key_strategy(),
        result_id in key_strategy(),
        body_digest in key_strategy(),
        responder in key_strategy(),
        now in 0u64..100_000,
        ttl in 1u64..10_000,
    ) {
        let expires_at = now.saturating_add(ttl);
        let mut coord = RequestCoordinator::new(1);
        prop_assert!(coord.is_empty());

        // Expired at submission never registers work.
        prop_assert_eq!(
            coord.observe(req_id, res_a, now, now),
            ShortCircuit::Expired
        );
        prop_assert!(coord.is_empty());

        // First live sight starts work; second attaches reusing res_a.
        prop_assert_eq!(
            coord.observe(req_id, res_a, expires_at, now),
            ShortCircuit::NewWork { reservation: res_a }
        );
        prop_assert_eq!(
            coord.observe(req_id, res_b, expires_at, now),
            ShortCircuit::Attached {
                reservation: res_a,
                attachments: 1,
            }
        );

        // Capacity 1 refuses a distinct live request rather than evicting live state.
        if req_id_2 != req_id {
            prop_assert_eq!(
                coord.observe(req_id_2, res_b, expires_at, now),
                ShortCircuit::LedgerFull
            );
        }

        let mut results = ResultSet::new();
        results.register(result_id, body_digest, responder, b"proof".to_vec());

        // Wrong reservation is refused.
        if res_b != res_a {
            prop_assert_eq!(
                coord.complete(req_id, res_b, results.clone()),
                Err(DedupError::ReservationMismatch)
            );
        }

        // Completion is idempotent for identical results.
        prop_assert_eq!(coord.complete(req_id, res_a, results.clone()), Ok(()));
        prop_assert_eq!(coord.complete(req_id, res_a, results.clone()), Ok(()));

        // Cached verdict obeys reauthorization gate.
        let cached = coord.observe(req_id, res_b, expires_at, now);
        prop_assert_eq!(
            cached.clone().reauthorized(|p| *p == responder),
            ShortCircuit::Cached { results }
        );
        prop_assert_eq!(
            cached.reauthorized(|p| *p != responder),
            ShortCircuit::ReauthorizationDenied
        );

        // Eviction survives through expiry so work never reruns.
        prop_assert!(coord.evict_results(&req_id, now));
        prop_assert_eq!(
            coord.observe(req_id, res_b, expires_at, now),
            ShortCircuit::ResultEvicted { reservation: res_a }
        );
        prop_assert_eq!(coord.prune(expires_at), 1);
        prop_assert!(coord.is_empty());
    }

    #[test]
    fn b27_claim_log_roundtrip_replies_and_evidence(
        seed in key_strategy(),
        claim_id in key_strategy(),
        reply_id in key_strategy(),
        policy_digest in key_strategy(),
        statement in prop::collection::vec(any::<u8>(), 1..128),
        issued_at in 0u64..100_000,
    ) {
        prop_assume!(claim_id != reply_id);
        let signing = SigningKey::from_bytes(&seed);
        let author_key = signing.verifying_key().to_bytes();
        let mut registry = BindingRegistry::new();
        registry.bind("author.example", author_key).expect("bind author");

        let claim_body = EventBody {
            event_id: claim_id,
            kind: EventKind::Claim,
            author: "author.example".to_owned(),
            author_key,
            subject: "subject.alpha".to_owned(),
            in_reply_to: None,
            statement: statement.clone(),
            issued_at,
            policy_digest,
            expires_at: issued_at.saturating_add(1_000),
        };
        let signed_claim = sign_event(&claim_body, &signing);
        let wire_claim = signed_claim.encode();
        let decoded = SignedEvent::decode(&wire_claim).expect("decode claim");
        prop_assert_eq!(&decoded, &signed_claim);
        prop_assert_eq!(
            SignedEvent::decode(&wire_claim[..wire_claim.len() - 1]),
            Err(ClaimError::Malformed)
        );

        // Oversized statement is rejected on append.
        let mut too_big = claim_body.clone();
        too_big.statement = vec![0x42u8; MAX_STATEMENT_BYTES + 1];
        let big_wire = sign_event(&too_big, &signing).encode();
        let mut log = ClaimLog::new();
        prop_assert_eq!(
            log.append(&registry, &big_wire),
            Err(ClaimError::StatementTooLarge {
                len: MAX_STATEMENT_BYTES + 1,
                max: MAX_STATEMENT_BYTES,
            })
        );

        // Append valid claim, reject duplicate id.
        prop_assert_eq!(log.append(&registry, &wire_claim), Ok(claim_id));
        prop_assert_eq!(
            log.append(&registry, &wire_claim),
            Err(ClaimError::DuplicateId(claim_id))
        );

        // Reply with wrong subject is refused.
        let wrong_reply = EventBody {
            event_id: reply_id,
            kind: EventKind::Reply,
            author: "author.example".to_owned(),
            author_key,
            subject: "subject.beta".to_owned(),
            in_reply_to: Some(claim_id),
            statement: statement.clone(),
            issued_at: issued_at.saturating_add(1),
            policy_digest,
            expires_at: issued_at.saturating_add(1_000),
        };
        prop_assert_eq!(
            log.append(&registry, &sign_event(&wrong_reply, &signing).encode()),
            Err(ClaimError::SubjectMismatch {
                target_subject: "subject.alpha".to_owned(),
                reply_subject: "subject.beta".to_owned(),
            })
        );

        // Same-subject reply succeeds; evidence never alters reputation scores.
        let mut ok_reply = wrong_reply;
        ok_reply.subject = "subject.alpha".to_owned();
        prop_assert_eq!(
            log.append(&registry, &sign_event(&ok_reply, &signing).encode()),
            Ok(reply_id)
        );
        prop_assert_eq!(log.len(), 2);
        for ev in log.evidence() {
            prop_assert!(!ev.alters_reputation_score());
            prop_assert_eq!(ev.reputation_delta(), 0);
        }
    }

    #[test]
    fn b28_takeover_responder_cause_and_window_partition(
        key1 in key_strategy(),
        key2 in key_strategy(),
        obj1 in key_strategy(),
        obj2 in key_strategy(),
        t_enroll in 1u64..100,
        delta_prior in 1u64..100,
        delta_suspect in 1u64..100,
        as_takeover in any::<bool>(),
    ) {
        prop_assume!(key1 != key2);
        prop_assert!(!Cause::KeyCompromise.server_hostile());
        prop_assert!(Cause::ServerTakeover.server_hostile());
        prop_assert!(Cause::Indeterminate.server_hostile());

        let t_prior = t_enroll + delta_prior;
        let suspected_from = t_prior + 1;
        let t_suspect = suspected_from + delta_suspect;
        let detected_at = t_suspect + 1;

        let mut resp = TakeoverResponder::new();
        resp.enroll_server("srv.example", key1, t_enroll)
            .expect("enroll server");
        resp.rotate("srv.example", key2, t_enroll + 1, 50)
            .expect("rotate key");

        resp.admit("rec-prior", obj1, key1, "srv.example", t_prior, None, b"a".to_vec())
            .expect("admit prior");
        resp.admit("rec-suspect", obj2, key1, "srv.example", t_suspect, None, b"b".to_vec())
            .expect("admit suspect");

        let kind = if as_takeover {
            IncidentKind::ServerTakeover
        } else {
            IncidentKind::KeyCompromise {
                keys: BTreeSet::from([key1]),
            }
        };
        let blast = resp
            .declare(
                Declaration {
                    incident_id: "inc-1".to_owned(),
                    server: "srv.example".to_owned(),
                    kind,
                    suspected_from,
                },
                detected_at,
            )
            .expect("declare incident");

        prop_assert!(blast.in_window(Window::Prior).contains("rec-prior"));
        prop_assert!(blast.in_window(Window::Suspect).contains("rec-suspect"));
        prop_assert_eq!(resp.incidents().len(), 1);
        let inc = &resp.incidents()[0];
        prop_assert_eq!(inc.peer_disabled, as_takeover);

        // Compromised key1 is always refused afterwards.
        prop_assert!(resp.decision(&key1, "srv.example", detected_at).is_err());
        // Uncompromised key2 is allowed after KeyCompromise, refused after ServerTakeover.
        if as_takeover {
            prop_assert_eq!(
                resp.decision(&key2, "srv.example", detected_at),
                Err(Refusal::RevokedKey)
            );
        } else {
            prop_assert_eq!(resp.decision(&key2, "srv.example", detected_at), Ok(()));
        }
    }
}
