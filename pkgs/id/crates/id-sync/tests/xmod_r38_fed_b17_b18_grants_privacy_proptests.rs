//! Run 38 cross-module property-based tests for `federation::slices::b17_query_grants`
//! and `federation::slices::b18_query_privacy` (Refs #4406).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::{BTreeMap, BTreeSet};

use ed25519_dalek::SigningKey;
use id_sync::federation::slices::b17_query_grants::{
    ChainError, Completeness, ForwardingReceipt, HOP_CEILING, OriginQuery, QueryError, RelayGrant,
    RelayedResponse, ResponseError, SignedResponse, verify_chain, verify_response,
};
use id_sync::federation::slices::b18_query_privacy::{
    Decision, Disclose, Field, Gate, GateError, MAX_RETENTION_SECS, PolicyError, PrivacyPolicy,
    Query, ReleaseError, ScopePolicy, Withheld, release,
};
use id_sync::federation::slices::b20_request_identity::{PeerKey, QueryBinding, RequestId};
use proptest::prelude::*;

fn signing_key(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

fn peer_key(seed: u8) -> PeerKey {
    signing_key(seed).verifying_key().to_bytes()
}

fn arb_completeness() -> impl Strategy<Value = Completeness> {
    prop_oneof![
        Just(Completeness::Unstated),
        Just(Completeness::Partial),
        Just(Completeness::Complete),
    ]
}

fn make_binding(
    query_digest: [u8; 32],
    scope: Vec<u8>,
    issued_at: u64,
    expires_at: u64,
    initial_max_hops: u32,
) -> QueryBinding {
    QueryBinding {
        query_digest,
        scope,
        issued_at,
        expires_at,
        initial_max_hops,
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    /// `OriginQuery::verify` enforces `HOP_CEILING`, exact expiry boundaries,
    /// request-id derivation, and signature integrity.
    #[test]
    fn b17_origin_query_hop_bound_expiry_and_tamper_invariants(
        origin_seed in 1u8..=200,
        nonce in prop::array::uniform32(any::<u8>()),
        query_digest in prop::array::uniform32(any::<u8>()),
        scope in prop::collection::vec(any::<u8>(), 1..24),
        issued_at in 100u64..10_000,
        ttl in 1u64..5_000,
        max_hops in 1u32..=HOP_CEILING,
        excess_hops in (HOP_CEILING + 1)..=(HOP_CEILING + 16),
    ) {
        let key = signing_key(origin_seed);
        let expires_at = issued_at + ttl;
        let binding = make_binding(query_digest, scope.clone(), issued_at, expires_at, max_hops);
        let query = OriginQuery::sign(&key, nonce, binding);

        prop_assert_eq!(query.verify(issued_at), Ok(()));
        prop_assert_eq!(query.verify(expires_at - 1), Ok(()));
        prop_assert_eq!(query.verify(expires_at), Err(QueryError::Expired));

        let mut bad_id = query.clone();
        bad_id.request_id = RequestId([bad_id.request_id.0[0] ^ 0xFF; 32]);
        prop_assert_eq!(bad_id.verify(issued_at), Err(QueryError::RequestIdMismatch));

        let mut bad_sig = query.clone();
        bad_sig.signature[0] ^= 0x01;
        prop_assert_eq!(bad_sig.verify(issued_at), Err(QueryError::BadSignature));

        let over_binding = make_binding(query_digest, scope, issued_at, expires_at, excess_hops);
        let over_query = OriginQuery::sign(&key, nonce, over_binding);
        prop_assert_eq!(over_query.verify(issued_at), Err(QueryError::HopBound));
    }

    /// Multi-hop `RelayGrant` chains track `GrantPath`, forbid expiry widening,
    /// and bind `SignedResponse` + `ForwardingReceipt` via `verify_response`.
    #[test]
    fn b17_grant_chain_and_relayed_response_invariants(
        origin_seed in 1u8..=40,
        relay1_seed in 41u8..=80,
        relay2_seed in 81u8..=120,
        responder_seed in 121u8..=160,
        nonce in prop::array::uniform32(any::<u8>()),
        query_digest in prop::array::uniform32(any::<u8>()),
        policy_digest in prop::array::uniform32(any::<u8>()),
        scope in prop::collection::vec(any::<u8>(), 1..16),
        payload in prop::collection::vec(any::<u8>(), 1..32),
        issued_at in 1_000u64..10_000,
        ttl in 10u64..1_000,
        completeness in arb_completeness(),
    ) {
        let origin_sk = signing_key(origin_seed);
        let relay1_sk = signing_key(relay1_seed);
        let relay2_sk = signing_key(relay2_seed);
        let responder_sk = signing_key(responder_seed);

        let relay1_pk = peer_key(relay1_seed);
        let relay2_pk = peer_key(relay2_seed);
        let responder_pk = peer_key(responder_seed);

        let expires_at = issued_at + ttl;
        let binding = make_binding(query_digest, scope.clone(), issued_at, expires_at, 3);
        let query = OriginQuery::sign(&origin_sk, nonce, binding);

        let g1 = RelayGrant::issue(&relay1_sk, &query, None, relay2_pk, expires_at - 1);
        let g2 = RelayGrant::issue(&relay2_sk, &query, Some(&g1), responder_pk, expires_at - 2);

        let path = verify_chain(&query, &[g1.clone(), g2.clone()], issued_at).expect("valid 2-hop chain");
        prop_assert_eq!(path.relays.clone(), vec![relay1_pk, relay2_pk]);
        prop_assert_eq!(path.holder, Some(responder_pk));
        // Production remaining_hops = max_hops - (depth + 1) (b17:462);
        // this binding has max_hops = 3 and depth 2, so 0 remain.
        prop_assert_eq!(path.remaining_hops, 0);
        prop_assert!(path.visits(&relay1_pk));
        prop_assert!(path.visits(&relay2_pk));
        prop_assert!(!path.visits(&responder_pk));

        // Expiry widening on child grant must fail closed.
        let widened = RelayGrant::issue(&relay2_sk, &query, Some(&g1), responder_pk, expires_at);
        prop_assert_eq!(
            verify_chain(&query, &[g1.clone(), widened], issued_at),
            Err(ChainError::ExpiryWidened { index: 1 })
        );

        // Build signed response + matching receipts for both relays.
        let mut resp = SignedResponse {
            request_id: query.request_id,
            responder_id: responder_pk,
            scope: scope.clone(),
            policy_digest,
            completeness,
            results: vec![payload],
            generated_at: issued_at + 1,
            signature: [0u8; 64],
        };
        resp.sign(&responder_sk);

        let r1 = ForwardingReceipt::issue(&relay1_sk, &g1, &resp, issued_at + 2);
        let r2 = ForwardingReceipt::issue(&relay2_sk, &g2, &resp, issued_at + 3);

        let relayed = RelayedResponse {
            response: resp.clone(),
            grants: vec![g1.clone(), g2.clone()],
            receipts: vec![r1.clone(), r2.clone()],
        };
        let verified = verify_response(&query, &relay1_pk, &relayed, issued_at + 3);
        prop_assert!(verified.is_ok());

        // Missing a receipt must fail with ReceiptCount.
        let missing_receipt = RelayedResponse {
            response: resp.clone(),
            grants: vec![g1.clone(), g2.clone()],
            receipts: vec![r1.clone()],
        };
        prop_assert_eq!(
            verify_response(&query, &relay1_pk, &missing_receipt, issued_at + 3),
            Err(ResponseError::ReceiptCount)
        );

        // Tampered responder signature must fail with BadResponderSignature.
        let mut bad_resp = resp;
        bad_resp.signature[0] ^= 0x80;
        let tampered = RelayedResponse {
            response: bad_resp,
            grants: vec![g1, g2],
            receipts: vec![r1, r2],
        };
        prop_assert_eq!(
            verify_response(&query, &relay1_pk, &tampered, issued_at + 3),
            Err(ResponseError::BadResponderSignature)
        );
    }

    /// `b18_query_privacy` validates disclosure policies fail-closed, withholds
    /// unauthorized or local-only scopes, and enforces `Gate` admission,
    /// tamper rejection, and expiry pruning across `b17` query identities.
    #[test]
    fn b18_policy_validation_release_and_gate_invariants(
        origin_seed in 1u8..=50,
        auth_seed in 51u8..=100,
        unauth_seed in 101u8..=150,
        nonce in prop::array::uniform32(any::<u8>()),
        query_digest in prop::array::uniform32(any::<u8>()),
        scope in prop::collection::vec(1u8..=126, 1..16),
        terms in prop::collection::vec(1u8..=126, 1..16),
        limit in prop::option::of(1u32..500),
        now in 1_000u64..10_000,
        ttl in 10u64..1_000,
        retention in 1u64..=MAX_RETENTION_SECS,
    ) {
        let origin_sk = signing_key(origin_seed);
        let origin_pk = peer_key(origin_seed);
        let auth_pk = peer_key(auth_seed);
        let unauth_pk = peer_key(unauth_seed);
        let expires_at = now + ttl;

        // Invalid policy: zero retention fails closed.
        let mut bad_scopes = BTreeMap::new();
        bad_scopes.insert(
            scope.clone(),
            ScopePolicy::Disclose(Disclose {
                recipients: BTreeSet::from([auth_pk]),
                fields: Field::ALL.into_iter().collect(),
                retention_secs: 0,
                relay: true,
                decision: Decision::Accepted,
            }),
        );
        prop_assert_eq!(
            PrivacyPolicy::new(bad_scopes),
            Err(PolicyError::ZeroRetention { scope: scope.clone() })
        );

        // Invalid policy: relay=true without Field::Origin fails closed.
        let mut no_origin_fields: BTreeSet<Field> = Field::ALL.into_iter().collect();
        no_origin_fields.remove(&Field::Origin);
        let mut bad_relay = BTreeMap::new();
        bad_relay.insert(
            scope.clone(),
            ScopePolicy::Disclose(Disclose {
                recipients: BTreeSet::from([auth_pk]),
                fields: no_origin_fields,
                retention_secs: retention,
                relay: true,
                decision: Decision::Mitigated,
            }),
        );
        prop_assert_eq!(
            PrivacyPolicy::new(bad_relay),
            Err(PolicyError::RelayNeedsOrigin { scope: scope.clone() })
        );

        // Valid policy with disclosing scope + a distinct local-only scope.
        let mut local_scope = scope.clone();
        local_scope.push(0xFF);
        let mut scopes = BTreeMap::new();
        scopes.insert(
            scope.clone(),
            ScopePolicy::Disclose(Disclose {
                recipients: BTreeSet::from([auth_pk]),
                fields: Field::ALL.into_iter().collect(),
                retention_secs: retention,
                relay: true,
                decision: Decision::Accepted,
            }),
        );
        scopes.insert(local_scope.clone(), ScopePolicy::LocalOnly);
        let policy = PrivacyPolicy::new(scopes).expect("valid privacy policy");

        let binding = make_binding(query_digest, scope.clone(), now, expires_at, 2);
        let oq = OriginQuery::sign(&origin_sk, nonce, binding);
        prop_assert_eq!(oq.verify(now), Ok(()));

        let query = Query {
            request_id: oq.request_id,
            origin: origin_pk,
            scope: scope.clone(),
            terms: terms.clone(),
            limit,
            expires_at,
        };

        // Expired release fails closed.
        prop_assert_eq!(
            release(&policy, &query, &[auth_pk, unauth_pk], expires_at),
            Err(ReleaseError::Expired)
        );

        let rel = release(&policy, &query, &[auth_pk, unauth_pk], now).expect("valid release");
        prop_assert_eq!(rel.recipients(), BTreeSet::from([auth_pk]));
        prop_assert_eq!(rel.withheld.get(&unauth_pk), Some(&Withheld::NotAuthorized));

        // Local-only scope withholds every candidate.
        let local_query = Query {
            scope: local_scope,
            ..query.clone()
        };
        let local_rel = release(&policy, &local_query, &[auth_pk], now).expect("local-only release");
        prop_assert!(local_rel.recipients().is_empty());
        prop_assert_eq!(local_rel.withheld.get(&auth_pk), Some(&Withheld::LocalOnly));

        // Gate enforces admission, exact disclosure match, and expiry.
        let mut gate = Gate::new();
        let disclosure = rel.sends.get(&auth_pk).expect("disclosed to auth_pk").clone();
        prop_assert_eq!(gate.send(auth_pk, &disclosure, now), Err(GateError::NotReleased));

        gate.admit(&rel);
        prop_assert_eq!(gate.held(), 1);

        let mut tampered = disclosure.clone();
        tampered.relay = false;
        prop_assert_eq!(gate.send(auth_pk, &tampered, now), Err(GateError::Mismatch));

        prop_assert_eq!(gate.send(auth_pk, &disclosure, now), Ok(()));
        prop_assert_eq!(gate.sent().len(), 1);

        gate.prune(expires_at);
        prop_assert_eq!(gate.held(), 0);
    }
}
