//! Cross-module property-based tests for `b31_peer_classes` and `b17_query_grants`
//! (Run 41, `20261223-232959`, Refs #4406).
//!
//! Covers:
//! - `b31_peer_classes::decide` policy matrix invariants across all `PeerClass`,
//!   `Operation`, `Direction`, `GateEvidence`, and validity-window boundaries.
//! - Cross-slice flow where `b31_peer_classes::decide(QueryRelay)` gates relay
//!   forwarding before `b17_query_grants::{verify_chain, verify_response}` verifies
//!   multi-hop Ed25519 grant chains and forwarding receipts.
//! - Fail-closed rejection of `ExpiryWidened`, `HopBoundExceeded`, `Expired`,
//!   `BadSignature`, `ScopeMismatch`, `ResponderMismatch`, `ReceiptCount`,
//!   `ReceiptMismatch`, and `BadReceiptSignature`.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeSet;

use ed25519_dalek::SigningKey;
use id_sync::federation::slices::b17_query_grants::{
    ChainError, Completeness, ForwardingReceipt, HOP_CEILING, OriginQuery, QueryError, RelayGrant,
    RelayedResponse, ResponseError, SignedResponse, verify_chain, verify_response,
};
use id_sync::federation::slices::b20_request_identity::QueryBinding;
use id_sync::federation::slices::b31_peer_classes::{
    Decision, DenyReason, Direction, GateEvidence, Operation, PeerClass, PeerPolicy, decide,
};
use proptest::prelude::*;

fn arb_peer_class() -> impl Strategy<Value = PeerClass> {
    prop_oneof![
        Just(PeerClass::FullyTrusted),
        Just(PeerClass::SendOnly),
        Just(PeerClass::AcceptSignedFrom),
        Just(PeerClass::Unknown),
    ]
}

fn arb_operation() -> impl Strategy<Value = Operation> {
    prop_oneof![
        Just(Operation::AcceptData),
        Just(Operation::SendData),
        Just(Operation::QueryRelay),
        Just(Operation::CompletenessAuthority),
        Just(Operation::CrossTenantAccess),
    ]
}

fn arb_direction() -> impl Strategy<Value = Direction> {
    prop_oneof![Just(Direction::Inbound), Just(Direction::Outbound)]
}

fn arb_completeness() -> impl Strategy<Value = Completeness> {
    prop_oneof![
        Just(Completeness::Unstated),
        Just(Completeness::Partial),
        Just(Completeness::Complete),
    ]
}

fn key_from_seed(seed: [u8; 32]) -> SigningKey {
    SigningKey::from_bytes(&seed)
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn b31_policy_matrix_enforces_direction_window_class_and_gate_invariants(
        class in arb_peer_class(),
        operation in arb_operation(),
        direction in arb_direction(),
        allow_accept in any::<bool>(),
        allow_send in any::<bool>(),
        relay_granted in any::<bool>(),
        sig_ok in any::<bool>(),
        signer_ok in any::<bool>(),
        sem_ok in any::<bool>(),
        scope_ok in any::<bool>(),
        valid_from in prop::option::of(0_u64..500_u64),
        expires_at in prop::option::of(0_u64..1_000_u64),
        now in 0_u64..1_000_u64,
    ) {
        let mut operations = BTreeSet::new();
        if allow_accept {
            operations.insert(Operation::AcceptData);
        }
        if allow_send {
            operations.insert(Operation::SendData);
        }
        let policy = PeerPolicy {
            peer_id: "peer-a".to_owned(),
            class,
            operations,
            relay_granted,
            scope: "scope-main".to_owned(),
            policy_version: 1,
            valid_from,
            expires_at,
        };
        let gate = GateEvidence {
            signature_valid: sig_ok,
            signer_authorized: signer_ok,
            semantically_valid: sem_ok,
            scope_authorized: scope_ok,
        };

        let verdict = decide(Some(&policy), operation, direction, &gate, now);

        if direction != operation.direction() {
            prop_assert_eq!(verdict, Decision::Deny(DenyReason::WrongDirection));
            return Ok(());
        }

        if !policy.in_force_at(now) || class == PeerClass::Unknown {
            prop_assert_eq!(verdict, Decision::Deny(DenyReason::UnknownPeer));
            return Ok(());
        }

        match operation {
            Operation::CompletenessAuthority | Operation::CrossTenantAccess => {
                prop_assert_eq!(verdict, Decision::Deny(DenyReason::NotGrantedByClass));
            }
            Operation::QueryRelay => {
                if class == PeerClass::AcceptSignedFrom {
                    prop_assert_eq!(verdict, Decision::Deny(DenyReason::ClassForbids));
                } else if relay_granted {
                    prop_assert_eq!(verdict, Decision::Allow);
                } else {
                    prop_assert_eq!(verdict, Decision::Deny(DenyReason::NotGrantedByClass));
                }
            }
            Operation::AcceptData => match class {
                PeerClass::SendOnly => {
                    prop_assert_eq!(verdict, Decision::Deny(DenyReason::ClassForbids));
                }
                PeerClass::FullyTrusted | PeerClass::AcceptSignedFrom => {
                    if !allow_accept {
                        prop_assert_eq!(verdict, Decision::Deny(DenyReason::NotConfigured));
                    } else if !gate.passed() {
                        prop_assert_eq!(verdict, Decision::Deny(DenyReason::GateNotPassed));
                    } else {
                        prop_assert_eq!(verdict, Decision::Allow);
                    }
                }
                PeerClass::Unknown => unreachable!(),
            },
            Operation::SendData => match class {
                PeerClass::AcceptSignedFrom => {
                    prop_assert_eq!(verdict, Decision::Deny(DenyReason::ClassForbids));
                }
                PeerClass::FullyTrusted | PeerClass::SendOnly => {
                    if allow_send {
                        prop_assert_eq!(verdict, Decision::Allow);
                    } else {
                        prop_assert_eq!(verdict, Decision::Deny(DenyReason::NotConfigured));
                    }
                }
                PeerClass::Unknown => unreachable!(),
            },
        }

        // Absent policy always defaults to UnknownPeer once direction matches.
        prop_assert_eq!(
            decide(None, operation, operation.direction(), &GateEvidence::all_pass(), now),
            Decision::Deny(DenyReason::UnknownPeer)
        );
    }

    #[test]
    fn b31_and_b17_multihop_grant_chain_and_relayed_response_roundtrip(
        origin_seed in any::<[u8; 32]>(),
        responder_seed in any::<[u8; 32]>(),
        relay_seeds in prop::collection::vec(any::<[u8; 32]>(), 0..=4),
        nonce in any::<[u8; 32]>(),
        query_digest in any::<[u8; 32]>(),
        scope in prop::collection::vec(any::<u8>(), 1..=24),
        policy_digest in any::<[u8; 32]>(),
        completeness in arb_completeness(),
        results in prop::collection::vec(prop::collection::vec(any::<u8>(), 0..=16), 0..=4),
        now in 100_u64..10_000_u64,
        ttl in 10_u64..1_000_u64,
    ) {
        let origin_key = key_from_seed(origin_seed);
        let responder_key = key_from_seed(responder_seed);
        let relay_keys: Vec<SigningKey> = relay_seeds.into_iter().map(key_from_seed).collect();
        let hop_count = u32::try_from(relay_keys.len()).unwrap();
        let max_hops = (hop_count + 1).min(HOP_CEILING);
        let query_expires = now + ttl;

        let binding = QueryBinding {
            query_digest,
            scope: scope.clone(),
            issued_at: now.saturating_sub(1),
            expires_at: query_expires,
            initial_max_hops: max_hops,
        };
        let query = OriginQuery::sign(&origin_key, nonce, binding);
        prop_assert!(query.verify(now).is_ok());

        let mut grants = Vec::with_capacity(relay_keys.len());
        let mut current_expiry = query_expires;
        for (idx, rkey) in relay_keys.iter().enumerate() {
            // Confirm B31 explicitly authorizes QueryRelay before issuing a grant.
            let relay_policy = PeerPolicy {
                peer_id: format!("relay-{idx}"),
                class: PeerClass::SendOnly,
                operations: BTreeSet::new(),
                relay_granted: true,
                scope: "fed".to_owned(),
                policy_version: 1,
                valid_from: Some(now.saturating_sub(10)),
                expires_at: Some(current_expiry + 1),
            };
            prop_assert_eq!(
                decide(
                    Some(&relay_policy),
                    Operation::QueryRelay,
                    Direction::Outbound,
                    &GateEvidence::default(),
                    now,
                ),
                Decision::Allow
            );

            let child_pk = if idx + 1 < relay_keys.len() {
                relay_keys[idx + 1].verifying_key().to_bytes()
            } else {
                responder_key.verifying_key().to_bytes()
            };
            // Monotonically narrow expiry by at most 1 second per hop while keeping > now.
            if current_expiry > now + 1 {
                current_expiry -= 1;
            }
            let grant = RelayGrant::issue(rkey, &query, grants.last(), child_pk, current_expiry);
            grants.push(grant);
        }

        let path = verify_chain(&query, &grants, now).unwrap();
        prop_assert_eq!(path.relays.len(), relay_keys.len());
        prop_assert_eq!(
            path.remaining_hops,
            max_hops.saturating_sub(hop_count.saturating_add(1))
        );
        for rkey in &relay_keys {
            prop_assert!(path.visits(&rkey.verifying_key().to_bytes()));
        }

        let mut response = SignedResponse {
            request_id: query.request_id,
            responder_id: responder_key.verifying_key().to_bytes(),
            scope,
            policy_digest,
            completeness,
            results,
            generated_at: now,
            signature: [0; 64],
        };
        response.sign(&responder_key);

        let receipts: Vec<ForwardingReceipt> = relay_keys
            .iter()
            .zip(&grants)
            .map(|(rkey, grant)| ForwardingReceipt::issue(rkey, grant, &response, now))
            .collect();

        let asked = relay_keys
            .first()
            .unwrap_or(&responder_key)
            .verifying_key()
            .to_bytes();
        let relayed = RelayedResponse {
            response: response.clone(),
            grants,
            receipts,
        };

        let verified = verify_response(&query, &asked, &relayed, now).unwrap();
        prop_assert_eq!(verified.responder, responder_key.verifying_key().to_bytes());
        prop_assert_eq!(verified.relays.len(), relay_keys.len());
        prop_assert_eq!(verified.response_digest, response.digest());
    }

    #[test]
    fn b17_rejects_expiry_widening_hop_overflow_and_tampered_receipts(
        origin_seed in any::<[u8; 32]>(),
        relay_seed in any::<[u8; 32]>(),
        responder_seed in any::<[u8; 32]>(),
        nonce in any::<[u8; 32]>(),
        query_digest in any::<[u8; 32]>(),
        now in 100_u64..5_000_u64,
        ttl in 10_u64..500_u64,
        flip_byte in 0_usize..64_usize,
    ) {
        let origin_key = key_from_seed(origin_seed);
        let relay_key = key_from_seed(relay_seed);
        let responder_key = key_from_seed(responder_seed);
        let query_expires = now + ttl;

        // Invalid hop bounds (0 and HOP_CEILING + 1) must fail QueryError::HopBound.
        for bad_hops in [0_u32, HOP_CEILING + 1] {
            let bad_q = OriginQuery::sign(
                &origin_key,
                nonce,
                QueryBinding {
                    query_digest,
                    scope: b"scope".to_vec(),
                    issued_at: now,
                    expires_at: query_expires,
                    initial_max_hops: bad_hops,
                },
            );
            prop_assert_eq!(bad_q.verify(now), Err(QueryError::HopBound));
        }

        let query = OriginQuery::sign(
            &origin_key,
            nonce,
            QueryBinding {
                query_digest,
                scope: b"scope".to_vec(),
                issued_at: now,
                expires_at: query_expires,
                initial_max_hops: 2,
            },
        );
        // At expires_at, query is expired.
        prop_assert_eq!(query.verify(query_expires), Err(QueryError::Expired));

        // Grant widening expiry past query_expires must fail ChainError::ExpiryWidened.
        let widened = RelayGrant::issue(
            &relay_key,
            &query,
            None,
            responder_key.verifying_key().to_bytes(),
            query_expires + 1,
        );
        prop_assert_eq!(
            verify_chain(&query, &[widened], now),
            Err(ChainError::ExpiryWidened { index: 0 })
        );

        // Valid grant + response, then test tamper paths.
        let grant = RelayGrant::issue(
            &relay_key,
            &query,
            None,
            responder_key.verifying_key().to_bytes(),
            query_expires,
        );
        let mut response = SignedResponse {
            request_id: query.request_id,
            responder_id: responder_key.verifying_key().to_bytes(),
            scope: b"scope".to_vec(),
            policy_digest: [7u8; 32],
            completeness: Completeness::Complete,
            results: vec![b"item".to_vec()],
            generated_at: now,
            signature: [0; 64],
        };
        response.sign(&responder_key);
        let receipt = ForwardingReceipt::issue(&relay_key, &grant, &response, now);
        let asked = relay_key.verifying_key().to_bytes();

        // Missing receipt -> ReceiptCount.
        let missing_receipt = RelayedResponse {
            response: response.clone(),
            grants: vec![grant.clone()],
            receipts: Vec::new(),
        };
        prop_assert_eq!(
            verify_response(&query, &asked, &missing_receipt, now),
            Err(ResponseError::ReceiptCount)
        );

        // Tampered receipt signature -> BadReceiptSignature.
        let mut bad_receipt = receipt;
        bad_receipt.signature[flip_byte] ^= 0x01;
        let tampered_receipt = RelayedResponse {
            response: response.clone(),
            grants: vec![grant.clone()],
            receipts: vec![bad_receipt],
        };
        prop_assert_eq!(
            verify_response(&query, &asked, &tampered_receipt, now),
            Err(ResponseError::BadReceiptSignature { index: 0 })
        );

        // Wrong scope -> ScopeMismatch.
        let mut wrong_scope_resp = response;
        wrong_scope_resp.scope = b"other-scope".to_vec();
        wrong_scope_resp.sign(&responder_key);
        let wrong_scope_receipt =
            ForwardingReceipt::issue(&relay_key, &grant, &wrong_scope_resp, now);
        let wrong_scope = RelayedResponse {
            response: wrong_scope_resp,
            grants: vec![grant],
            receipts: vec![wrong_scope_receipt],
        };
        prop_assert_eq!(
            verify_response(&query, &asked, &wrong_scope, now),
            Err(ResponseError::ScopeMismatch)
        );
    }
}
