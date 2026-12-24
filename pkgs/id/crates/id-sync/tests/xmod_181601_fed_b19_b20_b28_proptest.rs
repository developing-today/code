//! Cross-module property-based tests for `b19_signed_receipt`, `b20_request_identity`,
//! and `b28_takeover_response`.
//!
//! Run 38 (`20261223-181601`) — producer-complete, statically audited.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use ed25519_dalek::SigningKey;
use id_sync::federation::slices::b05_signer_binding::BindingRegistry;
use id_sync::federation::slices::b19_signed_receipt::{
    Assertion, Issuer, ReceiptContext, ReceiptError, ReceiptLedger, SignedReceipt, check_presence,
    verify,
};
use id_sync::federation::slices::b20_request_identity::{
    Classification, DedupLedger, QueryBinding, RequestId, RequestIdentity,
};
use id_sync::federation::slices::b28_takeover_response::{
    Declaration, IncidentKind, Refusal, TakeoverResponder,
};
use proptest::prelude::*;

proptest! {
    #[test]
    fn b19_signed_receipt_presence_encode_decode_verify_and_ledger(
        issuer_seed in any::<[u8; 32]>(),
        recipient_key in any::<[u8; 32]>(),
        receipt_id in any::<[u8; 32]>(),
        policy_digest in any::<[u8; 32]>(),
        challenge in any::<[u8; 32]>(),
        content in prop::collection::vec(any::<u8>(), 1..128),
        now in 1_000u64..50_000,
    ) {
        let key = SigningKey::from_bytes(&issuer_seed);
        let issuer = Issuer::new("issuer-a", key, policy_digest, 600);
        let mut bindings = BindingRegistry::new();
        bindings
            .bind("issuer-a", issuer.verifying_key())
            .expect("bind issuer");

        let ctx = ReceiptContext {
            receipt_id,
            recipient_key,
            issued_at: now,
            epoch: 1,
            valid_from: now,
            valid_until: now + 300,
        };
        let signed = issuer
            .verify_present(&content, challenge, "scope-a", ctx)
            .expect("sign presence receipt");
        let wire = signed.encode();
        let decoded = SignedReceipt::decode(&wire).expect("decode signed receipt");
        prop_assert_eq!(decoded.clone(), signed);

        prop_assert!(check_presence(&decoded.body, &content).is_ok());
        let mut wrong_content = content.clone();
        wrong_content[0] ^= 0xFF;
        prop_assert!(check_presence(&decoded.body, &wrong_content).is_err());

        let verified = verify(&bindings, &decoded, now + 10).expect("verify receipt");
        prop_assert_eq!(verified.assertion(), Assertion::VerifiedPresent);

        let mut ledger = ReceiptLedger::new();
        prop_assert!(ledger.is_empty());
        ledger.record(verified).expect("record receipt");
        prop_assert_eq!(ledger.len(), 1);
        prop_assert!(ledger.get(&receipt_id).is_some());

        // Retention past max_retention is rejected as UnboundedRetention.
        let over_cap = issuer.retain_until(
            decoded.body.payload_digest,
            "scope-a",
            now + 601,
            ctx,
        );
        prop_assert!(matches!(over_cap, Err(ReceiptError::UnboundedRetention { .. })), "expected UnboundedRetention");
    }

    #[test]
    fn b20_request_identity_and_dedup_ledger_lifecycle(
        origin in any::<[u8; 32]>(),
        nonce in any::<[u8; 32]>(),
        query_digest in any::<[u8; 32]>(),
        alt_digest in any::<[u8; 32]>(),
        outcome in any::<[u8; 32]>(),
        scope in prop::collection::vec(any::<u8>(), 1..24),
        issued_at in 1_000u64..50_000,
        ttl in 10u64..300,
    ) {
        prop_assume!(query_digest != alt_digest);
        let binding = QueryBinding {
            query_digest,
            scope: scope.clone(),
            issued_at,
            expires_at: issued_at + ttl,
            initial_max_hops: 3,
        };
        let id = RequestIdentity::new(origin, nonce, binding.clone());
        prop_assert!(id.binding_is_valid());
        prop_assert_eq!(id.id, RequestId::derive(&origin, &nonce, &binding));

        let mut ledger = DedupLedger::new(16, 30);
        prop_assert!(ledger.is_empty());
        prop_assert_eq!(ledger.observe(&id, issued_at + 1), Classification::New);
        prop_assert_eq!(ledger.observe(&id, issued_at + 2), Classification::DuplicateInFlight);

        // Reusing same origin+nonce with a different binding is Replay.
        let alt_binding = QueryBinding {
            query_digest: alt_digest,
            scope,
            issued_at,
            expires_at: issued_at + ttl,
            initial_max_hops: 3,
        };
        let replay_id = RequestIdentity::new(origin, nonce, alt_binding);
        prop_assert_eq!(ledger.observe(&replay_id, issued_at + 2), Classification::Replay);

        // Completing caches the deterministic outcome.
        ledger
            .complete(&id.id, outcome, issued_at + 3)
            .expect("complete in-flight request");
        prop_assert_eq!(ledger.cached_outcome(&id.id), Some(outcome));
        prop_assert_eq!(ledger.observe(&id, issued_at + 4), Classification::DuplicateCompleted);

        // At/past expiry is Expired, and pruning removes expired entries after grace window.
        prop_assert_eq!(ledger.observe(&id, issued_at + ttl), Classification::Expired);
        let pruned = ledger.prune(issued_at + ttl + 31);
        prop_assert_eq!(pruned, 1);
        prop_assert!(ledger.is_empty());
    }

    #[test]
    fn b28_takeover_responder_blocks_hostile_lineage_and_computes_blast_radius(
        seed1 in any::<[u8; 32]>(),
        seed2 in any::<[u8; 32]>(),
        obj1 in any::<[u8; 32]>(),
        obj2 in any::<[u8; 32]>(),
        enroll_at in 100u64..10_000,
    ) {
        prop_assume!(seed1 != seed2);
        let k1 = SigningKey::from_bytes(&seed1).verifying_key().to_bytes();
        let k2 = SigningKey::from_bytes(&seed2).verifying_key().to_bytes();

        let mut resp = TakeoverResponder::new();
        resp.enroll_server("srv-1", k1, enroll_at).expect("enroll server");
        resp.rotate("srv-1", k2, enroll_at + 10, 5).expect("rotate server key");

        resp.admit("rec-1", obj1, k1, "srv-1", enroll_at + 5, None, vec![1])
            .expect("admit pre-rotation");
        resp.admit("rec-2", obj2, k2, "srv-1", enroll_at + 20, None, vec![2])
            .expect("admit post-rotation");

        let blast = resp
            .declare(
                Declaration {
                    incident_id: "inc-1".to_owned(),
                    server: "srv-1".to_owned(),
                    kind: IncidentKind::ServerTakeover,
                    suspected_from: enroll_at + 10,
                },
                enroll_at + 30,
            )
            .expect("declare server takeover");
        prop_assert_eq!(resp.incidents().len(), 1);
        prop_assert!(resp.blast_radius("inc-1").is_some());
        prop_assert!(!blast.exposures.is_empty());

        // Hostile server and its lineage keys are refused after declaration.
        prop_assert!(matches!(
            resp.decision(&k2, "srv-1", enroll_at + 35),
            Err(Refusal::RevokedKey | Refusal::DisabledPeer | Refusal::HostileLineage)
        ));
    }
}
