#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! Cross-module property-based invariants for `b17_query_grants`,
//! `b19_signed_receipt`, and `b07_conflict_report`.

use ed25519_dalek::SigningKey;
use id_sync::federation::slices::b07_conflict_report::{
    VersionHeader, conflict_key,
};
use id_sync::federation::slices::b17_query_grants::{
    ChainError, Completeness, ForwardingReceipt, HOP_CEILING, OriginQuery, QueryError, RelayGrant,
    RelayedResponse, ResponseError, SignedResponse, verify_chain, verify_response,
};
use id_sync::federation::slices::b19_signed_receipt::{
    Assertion, ReceiptBody, ReceiptClaim, ReceiptError, SignedReceipt, check_presence,
    presence_response,
};
use id_sync::federation::slices::b20_request_identity::QueryBinding;
use id_sync::federation::slices::b32_ingest_gate::payload_digest;
use proptest::prelude::*;

proptest! {
    #[test]
    fn prop_b17_grant_chain_and_relayed_response_verification(
        origin_seed in 1_u8..60,
        relay_seed in 61_u8..120,
        resp_seed in 121_u8..180,
        nonce in any::<[u8; 32]>(),
        // A 1-grant chain needs initial_max_hops >= 2 (verify_chain
        // refuses hop_index >= max_hops, b17:443).
        max_hops in 2_u32..=HOP_CEILING,
        issued_at in 100_u64..1_000,
        ttl in 10_u64..500,
        grant_slack in 0_u64..500,
    ) {
        let origin_key = SigningKey::from_bytes(&[origin_seed; 32]);
        let relay_key = SigningKey::from_bytes(&[relay_seed; 32]);
        let resp_key = SigningKey::from_bytes(&[resp_seed; 32]);

        let expires_at = issued_at + ttl;
        let binding = QueryBinding {
            query_digest: [0x11; 32],
            scope: b"world:alpha".to_vec(),
            issued_at,
            expires_at,
            initial_max_hops: max_hops,
        };
        let query = OriginQuery::sign(&origin_key, nonce, binding.clone());
        prop_assert!(query.verify(issued_at).is_ok());
        prop_assert_eq!(query.verify(expires_at), Err(QueryError::Expired));

        let relay_id = relay_key.verifying_key().to_bytes();
        let resp_id = resp_key.verifying_key().to_bytes();
        let grant_exp = expires_at.saturating_sub(grant_slack % ttl);
        let grant = RelayGrant::issue(&relay_key, &query, None, resp_id, grant_exp);

        let path = verify_chain(&query, std::slice::from_ref(&grant), issued_at).unwrap();
        prop_assert_eq!(path.relays.clone(), vec![relay_id]);
        prop_assert_eq!(path.holder, Some(resp_id));
        // Production remaining_hops = max_hops - (depth + 1) (b17:462).
        prop_assert_eq!(path.remaining_hops, max_hops - 2);
        prop_assert!(path.visits(&relay_id));

        // Widening grant expiry beyond query expiry must be rejected.
        let widened = RelayGrant::issue(&relay_key, &query, None, resp_id, expires_at + 1);
        prop_assert!(matches!(
            verify_chain(&query, &[widened], issued_at),
            Err(ChainError::ExpiryWidened { .. })
        ), "expected ExpiryWidened");

        let mut response = SignedResponse {
            request_id: query.request_id,
            responder_id: resp_id,
            scope: binding.scope.clone(),
            policy_digest: [0x22; 32],
            completeness: Completeness::Complete,
            results: vec![b"hit-1".to_vec()],
            generated_at: issued_at,
            signature: [0; 64],
        };
        response.sign(&resp_key);
        let receipt = ForwardingReceipt::issue(&relay_key, &grant, &response, issued_at);
        let relayed = RelayedResponse {
            response: response.clone(),
            grants: vec![grant],
            receipts: vec![receipt],
        };

        let verified = verify_response(&query, &relay_id, &relayed, issued_at).unwrap();
        prop_assert_eq!(verified.responder, resp_id);
        prop_assert_eq!(verified.relays, vec![relay_id]);
        prop_assert_eq!(verified.response_digest, response.digest());

        // Asking a different peer than grants[0].relay_id must fail.
        prop_assert_eq!(
            verify_response(&query, &resp_id, &relayed, issued_at),
            Err(ResponseError::NotTheAskedPeer)
        );
    }

    #[test]
    fn prop_b19_presence_challenge_and_signed_receipt_roundtrip(
        content in prop::collection::vec(any::<u8>(), 1..128),
        challenge in any::<[u8; 32]>(),
        signer_key in any::<[u8; 32]>(),
        recipient_key in any::<[u8; 32]>(),
        issued_at in 10_u64..1_000,
    ) {
        let resp = presence_response(&challenge, &content);
        let body = ReceiptBody {
            receipt_id: [0xAA; 32],
            claim: ReceiptClaim::VerifiedPresent {
                challenge,
                response: resp,
            },
            // Production check_presence compares against b32
            // payload_digest (SHA-256 of content), not blake3.
            payload_digest: payload_digest(&content),
            signer: "peer-signer".to_owned(),
            signer_key,
            recipient_key,
            scope: "scope-a".to_owned(),
            issued_at,
            epoch: 1,
            policy_digest: [0x33; 32],
            valid_from: issued_at,
            valid_until: issued_at + 100,
        };
        prop_assert_eq!(body.claim.assertion(), Assertion::VerifiedPresent);
        prop_assert!(check_presence(&body, &content).is_ok());

        // Mutating content must fail check_presence with PresenceMismatch.
        let mut tampered = content;
        tampered[0] ^= 0x01;
        prop_assert_eq!(
            check_presence(&body, &tampered),
            Err(ReceiptError::PresenceMismatch)
        );

        let signed = SignedReceipt {
            body,
            signature: [0x55; 64],
        };
        let encoded = signed.encode();
        let decoded = SignedReceipt::decode(&encoded).unwrap();
        prop_assert_eq!(decoded, signed);
    }

    #[test]
    fn prop_b07_version_header_roundtrip_and_conflict_key_order_invariance(
        obj_id in any::<[u8; 32]>(),
        resolves in prop::option::of(any::<[u8; 32]>()),
        parents in prop::collection::vec(any::<[u8; 32]>(), 0..5),
        body in prop::collection::vec(any::<u8>(), 0..64),
    ) {
        // Production encode canonicalizes parents (BTreeSet: sorted,
        // deduped), so build the expected header the same way.
        let header = VersionHeader {
            object_id: obj_id,
            resolves,
            parents: {
                let mut v = parents.clone();
                v.sort();
                v.dedup();
                v
            },
            body,
        };
        let encoded = header.encode();
        let decoded = VersionHeader::decode(&encoded).unwrap();
        prop_assert_eq!(decoded, header);

        // conflict_key must be invariant to permutation of version IDs.
        let mut rev = parents.clone();
        rev.reverse();
        prop_assert_eq!(conflict_key(&parents), conflict_key(&rev));
    }
}
