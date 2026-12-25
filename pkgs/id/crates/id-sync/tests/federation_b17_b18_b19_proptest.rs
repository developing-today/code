//! Property-based tests for federation slices B17 (`b17_query_grants`),
//! B18 (`b18_query_privacy`), and B19 (`b19_signed_receipt`).
//!
//! Refs #4406, #20785.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, missing_docs)]

#[path = "../src/federation/slices/b05_signer_binding.rs"]
#[allow(dead_code)]
mod b05_signer_binding;

#[path = "../src/federation/slices/b20_request_identity.rs"]
#[allow(dead_code)]
mod b20_request_identity;

#[path = "../src/federation/slices/b32_ingest_gate.rs"]
#[allow(dead_code)]
mod b32_ingest_gate;

#[path = "../src/federation/slices/b17_query_grants.rs"]
#[allow(dead_code)]
mod b17_query_grants;

#[path = "../src/federation/slices/b18_query_privacy.rs"]
#[allow(dead_code)]
mod b18_query_privacy;

#[path = "../src/federation/slices/b19_signed_receipt.rs"]
#[allow(dead_code)]
mod b19_signed_receipt;

use std::collections::{BTreeMap, BTreeSet};

use b05_signer_binding::BindingRegistry;
use b17_query_grants::{
    ChainError, Completeness, ForwardingReceipt, HOP_CEILING, OriginQuery, QueryError, RelayGrant,
    RelayedResponse, ResponseError, SignedResponse, verify_chain, verify_response,
};
use b18_query_privacy::{
    Decision, Disclose, Field, Gate, GateError, MAX_RETENTION_SECS, PolicyError, PrivacyPolicy,
    Query, ScopePolicy, Withheld, release,
};
use b19_signed_receipt::{
    Assertion, Holding, InventoryObservation, Issuer, ReceiptContext, ReceiptError, ReceiptLedger,
    SignedReceipt, check_presence, verify,
};
use b20_request_identity::{QueryBinding, RequestId};
use b32_ingest_gate::{
    FreshnessWindow, IngestGate, IngressPath, SignerAuthorization, payload_digest, sign_envelope,
};
use ed25519_dalek::SigningKey;
use proptest::prelude::*;

proptest! {
    #[test]
    fn b17_origin_query_grant_chain_and_relayed_response_invariants(
        origin_seed in any::<[u8; 32]>(),
        relay1_seed in any::<[u8; 32]>(),
        relay2_seed in any::<[u8; 32]>(),
        resp_seed in any::<[u8; 32]>(),
        nonce in any::<[u8; 32]>(),
        query_digest in any::<[u8; 32]>(),
        policy_digest in any::<[u8; 32]>(),
        scope in prop::collection::vec(any::<u8>(), 1..24),
        result_item in prop::collection::vec(any::<u8>(), 1..32),
        issued_at in 100u64..10_000,
        ttl in 100u64..1_000,
        // A 2-grant chain needs initial_max_hops >= 3: verify_chain
        // refuses hop_index >= max_hops (b17:443).
        max_hops in 3u32..=HOP_CEILING,
    ) {
        let origin_sk = SigningKey::from_bytes(&origin_seed);
        let relay1_sk = SigningKey::from_bytes(&relay1_seed);
        let relay2_sk = SigningKey::from_bytes(&relay2_seed);
        let resp_sk = SigningKey::from_bytes(&resp_seed);
        let relay1_vk = relay1_sk.verifying_key().to_bytes();
        let relay2_vk = relay2_sk.verifying_key().to_bytes();
        let resp_vk = resp_sk.verifying_key().to_bytes();

        let expires_at = issued_at + ttl;
        let binding = QueryBinding {
            query_digest,
            scope: scope.clone(),
            issued_at,
            expires_at,
            initial_max_hops: max_hops,
        };
        let query = OriginQuery::sign(&origin_sk, nonce, binding);
        prop_assert_eq!(query.verify(issued_at), Ok(()));
        prop_assert_eq!(query.verify(expires_at), Err(QueryError::Expired));

        let g1_exp = expires_at - 10;
        let g2_exp = g1_exp - 10;
        let g1 = RelayGrant::issue(&relay1_sk, &query, None, relay2_vk, g1_exp);
        let g2 = RelayGrant::issue(&relay2_sk, &query, Some(&g1), resp_vk, g2_exp);

        let grant_path = verify_chain(&query, &[g1.clone(), g2.clone()], issued_at).unwrap();
        prop_assert_eq!(grant_path.relays, vec![relay1_vk, relay2_vk]);
        prop_assert_eq!(grant_path.holder, Some(resp_vk));
        // Production verify_chain: remaining = max_hops - (depth + 1)
        // (b17_query_grants.rs:462); depth is 2 here.
        prop_assert_eq!(grant_path.remaining_hops, max_hops.saturating_sub(3));

        // Widening expiry on child grant is rejected
        let widened = RelayGrant::issue(&relay2_sk, &query, Some(&g1), resp_vk, g1_exp + 1);
        prop_assert_eq!(
            verify_chain(&query, &[g1.clone(), widened], issued_at),
            Err(ChainError::ExpiryWidened { index: 1 })
        );

        let mut response = SignedResponse {
            request_id: query.request_id,
            responder_id: resp_vk,
            scope,
            policy_digest,
            completeness: Completeness::Complete,
            results: vec![result_item],
            generated_at: issued_at + 1,
            signature: [0u8; 64],
        };
        response.sign(&resp_sk);

        let r1 = ForwardingReceipt::issue(&relay1_sk, &g1, &response, issued_at + 2);
        let r2 = ForwardingReceipt::issue(&relay2_sk, &g2, &response, issued_at + 3);
        let relayed = RelayedResponse {
            response: response.clone(),
            grants: vec![g1.clone(), g2.clone()],
            receipts: vec![r1.clone(), r2],
        };

        let verified = verify_response(&query, &relay1_vk, &relayed, issued_at + 5).unwrap();
        prop_assert_eq!(verified.responder, resp_vk);
        prop_assert_eq!(verified.relays, vec![relay1_vk, relay2_vk]);
        prop_assert_eq!(verified.response_digest, response.digest());

        // Missing receipt is refused
        let missing_receipt = RelayedResponse {
            response,
            grants: vec![g1, g2],
            receipts: vec![r1],
        };
        prop_assert_eq!(
            verify_response(&query, &relay1_vk, &missing_receipt, issued_at + 5),
            Err(ResponseError::ReceiptCount)
        );
    }

    #[test]
    fn b18_policy_validation_and_release_gate_enforcement(
        origin in any::<[u8; 32]>(),
        auth_peer in any::<[u8; 32]>(),
        unauth_peer in any::<[u8; 32]>(),
        req_bytes in any::<[u8; 32]>(),
        terms in prop::collection::vec(any::<u8>(), 1..32),
        now in 100u64..10_000,
        ttl in 60u64..10_000,
        retention_secs in 1u64..=MAX_RETENTION_SECS,
    ) {
        prop_assume!(auth_peer != unauth_peer);

        // Relay without Origin is refused by PrivacyPolicy::new
        let mut bad_fields: BTreeSet<Field> = [Field::Terms, Field::Scope].into_iter().collect();
        let mut bad_scopes = BTreeMap::new();
        bad_scopes.insert(
            b"bad".to_vec(),
            ScopePolicy::Disclose(Disclose {
                recipients: [auth_peer].into_iter().collect(),
                fields: bad_fields.clone(),
                retention_secs: 60,
                relay: true,
                decision: Decision::Mitigated,
            }),
        );
        prop_assert!(matches!(
            PrivacyPolicy::new(bad_scopes),
            Err(PolicyError::RelayNeedsOrigin { .. })
        ), "expected RelayNeedsOrigin");

        // Valid mitigated policy (withholds Origin, Deadline, Limit; relay=false)
        bad_fields.insert(Field::Limit);
        let mut scopes = BTreeMap::new();
        scopes.insert(
            b"public".to_vec(),
            ScopePolicy::Disclose(Disclose {
                recipients: [auth_peer].into_iter().collect(),
                fields: bad_fields,
                retention_secs,
                relay: false,
                decision: Decision::Mitigated,
            }),
        );
        let policy = PrivacyPolicy::new(scopes).unwrap();

        let query = Query {
            request_id: RequestId(req_bytes),
            origin,
            scope: b"public".to_vec(),
            terms,
            limit: Some(10),
            expires_at: now + ttl,
        };

        let rel = release(&policy, &query, &[auth_peer, unauth_peer], now).unwrap();
        prop_assert_eq!(rel.withheld.get(&unauth_peer), Some(&Withheld::NotAuthorized));
        let disc = rel.sends.get(&auth_peer).expect("authorized peer released");
        prop_assert!(disc.origin.is_none());
        prop_assert!(disc.deadline.is_none());
        prop_assert!(disc.retain_until <= query.expires_at);
        prop_assert!(disc.retain_until <= now.saturating_add(MAX_RETENTION_SECS));

        let mut gate = Gate::new();
        gate.admit(&rel);
        prop_assert_eq!(gate.send(auth_peer, disc, now), Ok(()));
        prop_assert_eq!(gate.send(unauth_peer, disc, now), Err(GateError::NotReleased));

        let mut tampered = disc.clone();
        tampered.origin = Some(origin);
        prop_assert_eq!(gate.send(auth_peer, &tampered, now), Err(GateError::Mismatch));
    }

    #[test]
    fn b19_receipt_assertions_roundtrip_and_presence_check(
        issuer_seed in any::<[u8; 32]>(),
        recipient_key in any::<[u8; 32]>(),
        policy_digest in any::<[u8; 32]>(),
        event_id in any::<[u8; 32]>(),
        r1_id in any::<[u8; 32]>(),
        r2_id in any::<[u8; 32]>(),
        r3_id in any::<[u8; 32]>(),
        challenge in any::<[u8; 32]>(),
        content in prop::collection::vec(any::<u8>(), 1..64),
        issued_at in 100u64..10_000,
    ) {
        prop_assume!(r1_id != r2_id && r2_id != r3_id && r1_id != r3_id);
        let issuer_sk = SigningKey::from_bytes(&issuer_seed);
        let issuer_vk = issuer_sk.verifying_key().to_bytes();

        let mut registry = BindingRegistry::new();
        registry.bind("issuer-node", issuer_vk).unwrap();

        let issuer = Issuer::new("issuer-node", issuer_sk.clone(), policy_digest, 600);
        let mut scopes = BTreeSet::new();
        scopes.insert("world-sync".to_owned());
        let mut gate = IngestGate::new(
            vec![SignerAuthorization {
                identity: "issuer-node".to_owned(),
                verifying_key: issuer_vk,
                scopes,
            }],
            FreshnessWindow {
                max_age: 1000,
                max_future_skew: 60,
            },
        );

        let env = sign_envelope(&issuer_sk, "issuer-node", "world-sync", &content, event_id, issued_at);
        let ctx1 = ReceiptContext {
            receipt_id: r1_id,
            recipient_key,
            issued_at,
            epoch: 1,
            valid_from: issued_at,
            valid_until: issued_at + 500,
        };
        let (_adm, acc_receipt) = issuer.accept(&mut gate, IngressPath::Remote, &env, ctx1).unwrap();
        let acc_decoded = SignedReceipt::decode(&acc_receipt.encode()).unwrap();
        prop_assert_eq!(acc_decoded.clone(), acc_receipt);
        let acc_verified = verify(&registry, &acc_decoded, issued_at + 10).unwrap();
        prop_assert_eq!(acc_verified.assertion(), Assertion::Accepted);

        // Unbounded retention above max_retention is rejected
        let ctx2 = ReceiptContext {
            receipt_id: r2_id,
            recipient_key,
            issued_at,
            epoch: 1,
            valid_from: issued_at,
            valid_until: issued_at + 500,
        };
        prop_assert!(matches!(
            issuer.retain_until(payload_digest(&content), "world-sync", issued_at + 601, ctx2.clone()),
            Err(ReceiptError::UnboundedRetention { .. })
        ), "expected UnboundedRetention");
        let ret_receipt = issuer.retain_until(payload_digest(&content), "world-sync", issued_at + 300, ctx2).unwrap();
        let ret_verified = verify(&registry, &ret_receipt, issued_at + 10).unwrap();
        prop_assert_eq!(ret_verified.assertion(), Assertion::RetainedUntil);

        let ctx3 = ReceiptContext {
            receipt_id: r3_id,
            recipient_key,
            issued_at,
            epoch: 1,
            valid_from: issued_at,
            valid_until: issued_at + 500,
        };
        let pres_receipt = issuer.verify_present(&content, challenge, "world-sync", ctx3).unwrap();
        prop_assert_eq!(check_presence(&pres_receipt.body, &content), Ok(()));
        let mut wrong_content = content.clone();
        wrong_content[0] ^= 0xFF;
        prop_assert_eq!(check_presence(&pres_receipt.body, &wrong_content), Err(ReceiptError::PresenceMismatch));

        let mut ledger = ReceiptLedger::new();
        ledger.record(acc_verified).unwrap();
        ledger.record(ret_verified).unwrap();
        prop_assert_eq!(ledger.len(), 2);

        let obs = Holding::StoredUnverified(InventoryObservation {
            payload_digest: payload_digest(&content),
            observed_at: issued_at,
            location: "local-disk".to_owned(),
        });
        prop_assert!(!obs.admits_content());
    }
}
