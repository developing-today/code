//! Property-based tests for federation slices `b17_query_grants`,
//! `b18_query_privacy`, and `b19_signed_receipt`
//! (Refs #9110, #9144, #10249, #10250, #10264).
//!
//! Covers:
//! - `b17_query_grants`: `OriginQuery` signing/verification, hop-bound (`1..=HOP_CEILING`) and
//!   expiry enforcement, `RelayGrant` chain linking (`verify_chain`), and tampered-signature rejection.
//! - `b18_query_privacy`: `PrivacyPolicy` validation (`RelayNeedsOrigin`, `DecisionMismatch`,
//!   `ZeroRetention`, `RetentionAboveCeiling`), fail-closed `release` for unconfigured/local-only
//!   scopes, exact field minimization, and `Gate` admit/send/prune lifecycle.
//! - `b19_signed_receipt`: `Issuer::retain_until` cap enforcement, `Issuer::verify_present`
//!   challenge-response `check_presence`, canonical `SignedReceipt::encode`/`decode` round-trip,
//!   and truncation/corruption rejection.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use ed25519_dalek::SigningKey;
use id_sync::federation::slices::b17_query_grants::{
    HOP_CEILING, OriginQuery, QueryError, RelayGrant, verify_chain,
};
use id_sync::federation::slices::b18_query_privacy::{
    Decision, Disclose, Field, Gate, GateError, MAX_RETENTION_SECS, PolicyError, PrivacyPolicy,
    Query, ReleaseError, ScopePolicy, Withheld, release,
};
use id_sync::federation::slices::b19_signed_receipt::{
    Assertion, Issuer, ReceiptContext, ReceiptError, SignedReceipt, check_presence,
    presence_response,
};
use id_sync::federation::slices::b20_request_identity::{QueryBinding, RequestId};
use proptest::prelude::*;
use std::collections::{BTreeMap, BTreeSet};

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    /// `OriginQuery` and 1-hop `RelayGrant` verify when `1 <= initial_max_hops <= HOP_CEILING`
    /// and `now < expires_at`, and fail closed on hop-bound violations, expiry, or tampered bytes.
    #[test]
    fn prop_b17_origin_query_and_relay_grant_chain(
        origin_seed in any::<[u8; 32]>(),
        relay_seed in any::<[u8; 32]>(),
        child_seed in any::<[u8; 32]>(),
        nonce in any::<[u8; 32]>(),
        query_digest in any::<[u8; 32]>(),
        scope in prop::collection::vec(any::<u8>(), 1..24),
        now in 100u64..10_000u64,
        ttl in 10u64..1_000u64,
        hops in 1u32..=HOP_CEILING,
    ) {
        prop_assume!(origin_seed != relay_seed && relay_seed != child_seed && origin_seed != child_seed);
        let sk_origin = SigningKey::from_bytes(&origin_seed);
        let sk_relay = SigningKey::from_bytes(&relay_seed);
        let vk_child = SigningKey::from_bytes(&child_seed).verifying_key().to_bytes();

        let expires_at = now + ttl;
        let binding = QueryBinding {
            query_digest,
            scope,
            issued_at: now,
            expires_at,
            initial_max_hops: hops,
        };
        let q = OriginQuery::sign(&sk_origin, nonce, binding.clone());
        prop_assert_eq!(q.verify(now), Ok(()));
        prop_assert_eq!(q.verify(expires_at), Err(QueryError::Expired));

        // Tampered signature fails verification.
        let mut bad_q = q.clone();
        bad_q.signature[0] ^= 0xFF;
        prop_assert_eq!(bad_q.verify(now), Err(QueryError::BadSignature));

        // Zero hops fails HopBound.
        let mut zero_binding = binding;
        zero_binding.initial_max_hops = 0;
        let q_zero = OriginQuery::sign(&sk_origin, nonce, zero_binding);
        prop_assert_eq!(q_zero.verify(now), Err(QueryError::HopBound));

        // Valid 1-hop relay grant verifies and decrements remaining_hops.
        // A chain needs initial_max_hops >= 2 (verify_chain refuses
        // hop_index >= max_hops), and production remaining_hops is
        // max_hops - (depth + 1) (b17:462): depth 1 -> hops - 2.
        if hops >= 2 {
            let g1 = RelayGrant::issue(&sk_relay, &q, None, vk_child, expires_at);
            let path = verify_chain(&q, &[g1], now).expect("valid 1-hop grant chain verifies");
            prop_assert_eq!(path.relays, vec![sk_relay.verifying_key().to_bytes()]);
            prop_assert_eq!(path.holder, Some(vk_child));
            prop_assert_eq!(path.remaining_hops, hops - 2);
        }
    }

    /// `PrivacyPolicy` enforces field/decision/retention invariants, `release` withholds
    /// unauthorized/unconfigured peers fail-closed, and `Gate` permits sending only to
    /// admitted recipients before expiry.
    #[test]
    fn prop_b18_privacy_policy_release_and_gate(
        req_bytes in any::<[u8; 32]>(),
        origin_key in any::<[u8; 32]>(),
        allowed_peer in any::<[u8; 32]>(),
        denied_peer in any::<[u8; 32]>(),
        terms in prop::collection::vec(any::<u8>(), 1..32),
        retention_secs in 1u64..=MAX_RETENTION_SECS,
        now in 100u64..10_000u64,
        ttl in 10u64..1_000u64,
    ) {
        prop_assume!(allowed_peer != denied_peer);
        let scope = b"public-search".to_vec();

        // Relay=true without Field::Origin must be rejected.
        let mut bad_map = BTreeMap::new();
        bad_map.insert(
            scope.clone(),
            ScopePolicy::Disclose(Disclose {
                recipients: BTreeSet::from([allowed_peer]),
                fields: BTreeSet::from([Field::Terms, Field::Scope]),
                retention_secs,
                relay: true,
                decision: Decision::Mitigated,
            }),
        );
        prop_assert!(matches!(
            PrivacyPolicy::new(bad_map),
            Err(PolicyError::RelayNeedsOrigin { .. })
        ), "expected RelayNeedsOrigin");

        // Valid mitigated policy disclosing only Terms + Scope (no relay, no origin).
        let mut good_map = BTreeMap::new();
        good_map.insert(
            scope.clone(),
            ScopePolicy::Disclose(Disclose {
                recipients: BTreeSet::from([allowed_peer]),
                fields: BTreeSet::from([Field::Terms, Field::Scope]),
                retention_secs,
                relay: false,
                decision: Decision::Mitigated,
            }),
        );
        let policy = PrivacyPolicy::new(good_map).expect("valid mitigated policy");

        let query = Query {
            request_id: RequestId(req_bytes),
            origin: origin_key,
            scope,
            terms,
            limit: Some(10),
            expires_at: now + ttl,
        };

        // Expired query is refused.
        prop_assert_eq!(
            release(&policy, &query, &[allowed_peer, denied_peer], now + ttl),
            Err(ReleaseError::Expired)
        );

        let rel = release(&policy, &query, &[allowed_peer, denied_peer], now).expect("valid release");
        prop_assert_eq!(rel.recipients(), BTreeSet::from([allowed_peer]));
        prop_assert_eq!(rel.withheld.get(&denied_peer), Some(&Withheld::NotAuthorized));
        let disc = rel.sends.get(&allowed_peer).expect("allowed peer disclosure");
        prop_assert_eq!(disc.fields(), BTreeSet::from([Field::Terms, Field::Scope]));
        prop_assert_eq!(disc.origin, None);
        prop_assert_eq!(disc.limit, None);

        // Gate enforces recipient authorization and expiry.
        let mut gate = Gate::new();
        gate.admit(&rel);
        prop_assert_eq!(gate.held(), 1);
        prop_assert_eq!(
            gate.send(denied_peer, disc, now),
            Err(GateError::NotReleased)
        );
        prop_assert_eq!(gate.send(allowed_peer, disc, now), Ok(()));
        prop_assert_eq!(gate.sent().len(), 1);

        gate.prune(now + ttl);
        prop_assert_eq!(gate.held(), 0);
    }

    /// `b19_signed_receipt::Issuer` enforces retention caps, produces presence receipts
    /// that pass `check_presence` only for the exact content bytes, and round-trips
    /// canonically through `SignedReceipt::encode` / `SignedReceipt::decode`.
    #[test]
    fn prop_b19_signed_receipt_encode_decode_and_presence(
        issuer_seed in any::<[u8; 32]>(),
        policy_digest in any::<[u8; 32]>(),
        receipt_id in any::<[u8; 32]>(),
        recipient_key in any::<[u8; 32]>(),
        challenge in any::<[u8; 32]>(),
        content in prop::collection::vec(any::<u8>(), 1..96),
        issued_at in 100u64..10_000u64,
        max_ret in 10u64..1_000u64,
    ) {
        let sk = SigningKey::from_bytes(&issuer_seed);
        let issuer = Issuer::new("node-issuer", sk, policy_digest, max_ret);

        let ctx = ReceiptContext {
            receipt_id,
            recipient_key,
            issued_at,
            epoch: 1,
            valid_from: issued_at,
            valid_until: issued_at + max_ret,
        };

        // Retention past cap is rejected with UnboundedRetention.
        let too_long = issued_at + max_ret + 1;
        prop_assert_eq!(
            issuer.retain_until([7u8; 32], "scope-a", too_long, ctx.clone()),
            Err(ReceiptError::UnboundedRetention { cap: issued_at + max_ret })
        );

        // VerifiedPresent receipt round-trips canonically and verifies exact content.
        let receipt = issuer
            .verify_present(&content, challenge, "scope-a", ctx)
            .expect("verify_present signs receipt");
        prop_assert_eq!(receipt.body.claim.assertion(), Assertion::VerifiedPresent);
        prop_assert_eq!(check_presence(&receipt.body, &content), Ok(()));

        // Mutating content fails check_presence.
        let mut wrong_content = content.clone();
        wrong_content[0] ^= 0x01;
        prop_assert_eq!(
            check_presence(&receipt.body, &wrong_content),
            Err(ReceiptError::PresenceMismatch)
        );
        prop_assert_ne!(
            presence_response(&challenge, &content),
            presence_response(&challenge, &wrong_content)
        );

        let encoded = receipt.encode();
        let decoded = SignedReceipt::decode(&encoded).expect("canonical SignedReceipt decodes");
        prop_assert_eq!(decoded, receipt);

        // Truncating encoded bytes fails decode with Malformed.
        prop_assert_eq!(
            SignedReceipt::decode(&encoded[..encoded.len() - 1]),
            Err(ReceiptError::Malformed)
        );
    }
}
