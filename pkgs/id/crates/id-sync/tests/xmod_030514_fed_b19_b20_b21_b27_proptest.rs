#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! Cross-module property-based tests for federation slices `b19_signed_receipt`,
//! `b20_request_identity`, `b21_result_dedup`, and `b27_claim_log` (`#4406`, `#20785`).
//!
//! Covers:
//! - `b19_signed_receipt`: `presence_response` determinism and sensitivity,
//!   `Issuer::retain_until` retention cap enforcement, `Issuer::verify_present`
//!   + `SignedReceipt` wire round-trip + `verify` + `check_presence` + `ReceiptLedger`.
//! - `b20_request_identity`: `QueryBinding` canonical digest sensitivity,
//!   `DedupLedger` state transitions (`New`, `DuplicateInFlight`,
//!   `DuplicateCompleted`, `Replay`, `Expired`) and `cached_outcome`.
//! - `b21_result_dedup`: `ResultSet::register` merge/conflict semantics,
//!   order-independent `ResultSet::digest`, and `RequestCoordinator`
//!   short-circuit + eviction (`NewWork`, `Attached`, `Cached`, `ResultEvicted`, `Expired`).
//! - `b27_claim_log`: `SignedEvent` encode/decode round-trip, `ClaimLog::append`
//!   for bound `Claim` and `Reply` pairs, `Evidence` non-reputation invariants,
//!   and `MAX_STATEMENT_BYTES` rejection.

use ed25519_dalek::SigningKey;
use id_sync::federation::slices::b05_signer_binding::BindingRegistry;
use id_sync::federation::slices::b19_signed_receipt::{
    self, Assertion, Issuer, ReceiptContext, ReceiptError, ReceiptLedger, SignedReceipt,
    check_presence, presence_response,
};
use id_sync::federation::slices::b20_request_identity::{
    Classification, DedupLedger, QueryBinding, RequestIdentity,
};
use id_sync::federation::slices::b21_result_dedup::{
    Registration, RequestCoordinator, ResultSet, ShortCircuit, reauthorize,
};
use id_sync::federation::slices::b27_claim_log::{
    ClaimError, ClaimLog, EventBody, EventKind, MAX_STATEMENT_BYTES, SignedEvent, sign_event,
};
use proptest::prelude::*;

fn ascii_id_strategy() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9_-]{1,15}"
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    #[test]
    fn b19_presence_response_is_deterministic_and_sensitive(
        challenge in any::<[u8; 32]>(),
        content in prop::collection::vec(any::<u8>(), 1..128),
        flip_idx in 0usize..32,
    ) {
        let r1 = presence_response(&challenge, &content);
        let r2 = presence_response(&challenge, &content);
        prop_assert_eq!(r1, r2);

        let mut alt_challenge = challenge;
        alt_challenge[flip_idx] ^= 0x01;
        prop_assert_ne!(presence_response(&alt_challenge, &content), r1);

        let mut alt_content = content.clone();
        alt_content[0] ^= 0x01;
        prop_assert_ne!(presence_response(&challenge, &alt_content), r1);
    }

    #[test]
    fn b19_signed_receipt_round_trips_and_enforces_retention_cap(
        signer_seed in any::<[u8; 32]>(),
        receipt_id in any::<[u8; 32]>(),
        recipient_key in any::<[u8; 32]>(),
        policy_digest in any::<[u8; 32]>(),
        challenge in any::<[u8; 32]>(),
        content in prop::collection::vec(any::<u8>(), 1..96),
        signer_name in ascii_id_strategy(),
        scope in ascii_id_strategy(),
        issued_at in 100u64..10_000,
        max_retention in 10u64..500,
        extra_over_cap in 1u64..200,
    ) {
        let signing_key = SigningKey::from_bytes(&signer_seed);
        let issuer = Issuer::new(&signer_name, signing_key, policy_digest, max_retention);
        let mut registry = BindingRegistry::new();
        registry.bind(&signer_name, issuer.verifying_key()).unwrap();

        let ctx = ReceiptContext {
            receipt_id,
            recipient_key,
            issued_at,
            epoch: 1,
            valid_from: issued_at,
            valid_until: issued_at.saturating_add(max_retention),
        };

        // Retention exceeding cap must fail closed with UnboundedRetention.
        let over_until = issued_at.saturating_add(max_retention).saturating_add(extra_over_cap);
        let cap_err = issuer.retain_until([0x5Au8; 32], &scope, over_until, ctx.clone());
        prop_assert!(matches!(cap_err, Err(ReceiptError::UnboundedRetention { .. })), "expected Err");

        // Retention at or before issued_at must fail closed with InvalidInterval.
        let invalid_err = issuer.retain_until([0x5Au8; 32], &scope, issued_at, ctx.clone());
        prop_assert!(matches!(invalid_err, Err(ReceiptError::InvalidInterval)));

        // Valid verified_present receipt round-trips over wire and verifies cleanly.
        let signed = issuer.verify_present(&content, challenge, &scope, ctx).unwrap();
        let wire = signed.encode();
        let decoded = SignedReceipt::decode(&wire).unwrap();
        prop_assert_eq!(&decoded, &signed);
        prop_assert_eq!(decoded.body.claim.assertion(), Assertion::VerifiedPresent);

        let verified = b19_signed_receipt::verify(&registry, &decoded, issued_at).unwrap();
        prop_assert_eq!(verified.assertion(), Assertion::VerifiedPresent);
        prop_assert!(check_presence(&verified.receipt.body, &content).is_ok());

        let mut tampered = content.clone();
        tampered[0] ^= 0xFF;
        prop_assert!(check_presence(&verified.receipt.body, &tampered).is_err());

        let mut ledger = ReceiptLedger::new();
        prop_assert!(ledger.is_empty());
        ledger.record(verified.clone()).unwrap();
        prop_assert_eq!(ledger.len(), 1);
        prop_assert!(ledger.get(&receipt_id).is_some());
        prop_assert!(ledger.record(verified).is_ok());
        prop_assert_eq!(ledger.len(), 1);
    }

    #[test]
    fn b20_request_identity_and_dedup_ledger_lifecycle(
        origin in any::<[u8; 32]>(),
        nonce in any::<[u8; 32]>(),
        query_digest in any::<[u8; 32]>(),
        outcome in any::<[u8; 32]>(),
        scope in prop::collection::vec(any::<u8>(), 1..32),
        issued_at in 100u64..10_000,
        ttl in 10u64..500,
        max_hops in 1u32..16,
    ) {
        let expires_at = issued_at.saturating_add(ttl);
        let binding = QueryBinding {
            query_digest,
            scope: scope.clone(),
            issued_at,
            expires_at,
            initial_max_hops: max_hops,
        };
        let identity = RequestIdentity::new(origin, nonce, binding.clone());
        prop_assert!(identity.binding_is_valid());

        let mut ledger = DedupLedger::new(16, 60);
        prop_assert!(ledger.is_empty());
        prop_assert_eq!(ledger.observe(&identity, issued_at), Classification::New);
        prop_assert_eq!(ledger.len(), 1);
        prop_assert_eq!(ledger.observe(&identity, issued_at), Classification::DuplicateInFlight);

        // Reusing the same (origin, nonce) for a different query digest is a Replay.
        let mut alt_digest = query_digest;
        alt_digest[0] ^= 0x01;
        let alt_binding = QueryBinding {
            query_digest: alt_digest,
            scope,
            issued_at,
            expires_at,
            initial_max_hops: max_hops,
        };
        let replay_id = RequestIdentity::new(origin, nonce, alt_binding);
        prop_assert_eq!(ledger.observe(&replay_id, issued_at), Classification::Replay);

        // Completing the request caches the deterministic outcome.
        ledger.complete(&identity, outcome).unwrap();
        prop_assert_eq!(ledger.cached_outcome(&identity.id), Some(outcome));
        prop_assert_eq!(ledger.observe(&identity, issued_at), Classification::DuplicateCompleted);

        // At or after expiry, the ledger classifies the request as Expired.
        prop_assert_eq!(ledger.observe(&identity, expires_at), Classification::Expired);
    }

    #[test]
    fn b21_result_set_order_independence_and_coordinator_short_circuit(
        req_id in any::<[u8; 32]>(),
        resv_id in any::<[u8; 32]>(),
        id_a in any::<[u8; 32]>(),
        id_b in any::<[u8; 32]>(),
        body_a in any::<[u8; 32]>(),
        body_b in any::<[u8; 32]>(),
        peer_1 in any::<[u8; 32]>(),
        peer_2 in any::<[u8; 32]>(),
        now in 100u64..10_000,
        ttl in 10u64..500,
    ) {
        prop_assume!(id_a != id_b);
        let mut set_ab = ResultSet::new();
        prop_assert_eq!(set_ab.register(id_a, body_a, peer_1, vec![1]), Registration::New);
        prop_assert_eq!(set_ab.register(id_a, body_a, peer_2, vec![2]), Registration::Merged);

        let mut bad_body_a = body_a;
        bad_body_a[0] ^= 0x80;
        prop_assert_eq!(
            set_ab.register(id_a, bad_body_a, peer_2, vec![3]),
            Registration::ConflictingBody
        );
        prop_assert_eq!(set_ab.register(id_b, body_b, peer_1, vec![4]), Registration::New);
        prop_assert_eq!(set_ab.len(), 2);

        let mut set_ba = ResultSet::new();
        let _ = set_ba.register(id_b, body_b, peer_1, vec![4]);
        let _ = set_ba.register(id_a, body_a, peer_1, vec![1]);
        let _ = set_ba.register(id_a, body_a, peer_2, vec![2]);
        prop_assert_eq!(set_ab.digest(), set_ba.digest());
        prop_assert!(reauthorize(&set_ab, |_| true));
        prop_assert!(!reauthorize(&set_ab, |_| false));

        let expires_at = now.saturating_add(ttl);
        let mut coord = RequestCoordinator::new(8);
        prop_assert_eq!(
            coord.observe(req_id, resv_id, expires_at, now),
            ShortCircuit::NewWork { reservation: resv_id }
        );
        prop_assert_eq!(
            coord.observe(req_id, resv_id, expires_at, now),
            ShortCircuit::Attached {
                reservation: resv_id,
                attachments: 1,
            }
        );

        coord.complete(req_id, resv_id, set_ab.clone()).unwrap();
        prop_assert_eq!(
            coord.observe(req_id, resv_id, expires_at, now),
            ShortCircuit::Cached { results: set_ab }
        );
        prop_assert!(coord.evict_results(&req_id, now));
        prop_assert_eq!(
            coord.observe(req_id, resv_id, expires_at, now),
            ShortCircuit::ResultEvicted { reservation: resv_id }
        );
        prop_assert_eq!(
            coord.observe(req_id, resv_id, expires_at, expires_at),
            ShortCircuit::Expired
        );
    }

    #[test]
    fn b27_claim_log_round_trips_and_enforces_non_reputation_and_bounds(
        author_seed in any::<[u8; 32]>(),
        claim_id in any::<[u8; 32]>(),
        reply_id in any::<[u8; 32]>(),
        policy_digest in any::<[u8; 32]>(),
        author in ascii_id_strategy(),
        subject in ascii_id_strategy(),
        statement in prop::collection::vec(any::<u8>(), 1..128),
        reply_stmt in prop::collection::vec(any::<u8>(), 1..128),
        issued_at in 100u64..10_000,
    ) {
        prop_assume!(claim_id != reply_id);
        let signing_key = SigningKey::from_bytes(&author_seed);
        let author_key = signing_key.verifying_key().to_bytes();

        let mut registry = BindingRegistry::new();
        registry.bind(&author, author_key).unwrap();

        let claim_body = EventBody {
            event_id: claim_id,
            kind: EventKind::Claim,
            author: author.clone(),
            author_key,
            subject: subject.clone(),
            in_reply_to: None,
            statement,
            issued_at,
            policy_digest,
            expires_at: issued_at.saturating_add(1_000),
        };
        let signed_claim = sign_event(&claim_body, &signing_key);
        let claim_wire = signed_claim.encode();
        prop_assert_eq!(SignedEvent::decode(&claim_wire).unwrap(), signed_claim);

        let reply_body = EventBody {
            event_id: reply_id,
            kind: EventKind::Reply,
            author: author.clone(),
            author_key,
            subject: subject.clone(),
            in_reply_to: Some(claim_id),
            statement: reply_stmt,
            issued_at: issued_at.saturating_add(1),
            policy_digest,
            expires_at: issued_at.saturating_add(1_000),
        };
        let signed_reply = sign_event(&reply_body, &signing_key);
        let reply_wire = signed_reply.encode();

        let mut log = ClaimLog::new();
        prop_assert_eq!(log.append(&registry, &claim_wire).unwrap(), claim_id);
        prop_assert_eq!(log.append(&registry, &reply_wire).unwrap(), reply_id);
        prop_assert_eq!(log.len(), 2);

        for ev in log.evidence() {
            prop_assert!(!ev.alters_reputation_score());
            prop_assert_eq!(ev.reputation_delta(), 0);
        }

        // Oversized statement must be rejected cleanly with StatementTooLarge.
        let oversized_body = EventBody {
            event_id: [0xEEu8; 32],
            kind: EventKind::Claim,
            author,
            author_key,
            subject,
            in_reply_to: None,
            statement: vec![0x41u8; MAX_STATEMENT_BYTES + 1],
            issued_at,
            policy_digest,
            expires_at: issued_at.saturating_add(1_000),
        };
        let oversized_wire = sign_event(&oversized_body, &signing_key).encode();
        prop_assert!(matches!(
            log.append(&registry, &oversized_wire),
            Err(ClaimError::StatementTooLarge { .. })
        ), "expected Err");
    }
}

#[test]
fn b19_and_b27_enum_schema_tables_are_distinct() {
    let assertions: Vec<&str> = Assertion::ALL.iter().map(|a| a.as_str()).collect();
    assert_eq!(
        assertions,
        vec!["accepted", "retained_until", "verified_present"]
    );

    let kinds: Vec<&str> = EventKind::ALL.iter().map(|k| k.as_str()).collect();
    assert_eq!(kinds, vec!["claim", "reply"]);
}
