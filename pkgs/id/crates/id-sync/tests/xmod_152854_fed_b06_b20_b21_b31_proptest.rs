//! Cross-module property-based tests for federation slices `b06_rejection_events`,
//! `b20_request_identity`, `b21_result_dedup`, and `b31_peer_classes`
//! (run 20261223-152854).
//!
//! Verifies outcome-neutral hash-chained rejection logging in B06, request
//! identity / dedup ledger and result-coordinator agreement across B20 and B21,
//! responder reauthorization fail-closed semantics in B21, and strict gate +
//! direction + non-escalation invariants in B31.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeSet;

use ed25519_dalek::SigningKey;
use id_sync::federation::slices::b06_rejection_events::{
    GENESIS, ObservedGate, Visibility, policy_digest, verify_chain,
};
use id_sync::federation::slices::b20_request_identity::{
    Classification, DedupLedger, QueryBinding, RequestId, RequestIdentity,
};
use id_sync::federation::slices::b21_result_dedup::{
    Registration, RequestCoordinator, ResultSet, ShortCircuit,
};
use id_sync::federation::slices::b31_peer_classes::{
    Decision, DenyReason, Direction, GateEvidence, Operation, PeerClass, PeerPolicy, decide,
};
use id_sync::federation::slices::b32_ingest_gate::{
    FreshnessWindow, IngestGate, IngressPath, SignerAuthorization, sign_envelope,
};
use proptest::prelude::*;

fn arb_ingress_path() -> impl Strategy<Value = IngressPath> {
    prop_oneof![
        Just(IngressPath::Local),
        Just(IngressPath::Loopback),
        Just(IngressPath::Internal),
        Just(IngressPath::Hosted),
        Just(IngressPath::Remote),
    ]
}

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

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    #[test]
    fn prop_b06_observed_gate_matches_bare_gate_and_hash_chain(
        ops in prop::collection::vec(
            (arb_ingress_path(), 0_u8..5, prop::collection::vec(any::<u8>(), 0..32)),
            1..20
        )
    ) {
        let now = 10_000_u64;
        let freshness = FreshnessWindow {
            max_age: 600,
            max_future_skew: 30,
        };
        let alice_key = SigningKey::from_bytes(&[7_u8; 32]);
        let carol_key = SigningKey::from_bytes(&[11_u8; 32]);

        let signers = vec![SignerAuthorization {
            identity: "alice".to_owned(),
            verifying_key: alice_key.verifying_key().to_bytes(),
            scopes: ["sync".to_owned()].into_iter().collect::<BTreeSet<_>>(),
        }];

        let mut bare = IngestGate::new(signers.clone(), freshness);
        let mut observed = ObservedGate::new(signers.clone(), freshness);
        prop_assert_eq!(observed.policy_digest(), policy_digest(&signers, freshness));
        prop_assert_eq!(observed.log().head(), GENESIS);

        let mut expected_rejections = 0_usize;
        for (idx, (path, kind, payload)) in ops.into_iter().enumerate() {
            let mut event_id = [0_u8; 32];
            event_id[0] = idx as u8;
            event_id[1] = kind;

            let env = match kind {
                0 => sign_envelope(&alice_key, "alice", "sync", &payload, event_id, now),
                1 => sign_envelope(&alice_key, "alice", "forbidden", &payload, event_id, now),
                2 => sign_envelope(&carol_key, "carol", "sync", &payload, event_id, now),
                3 => sign_envelope(&alice_key, "alice", "sync", &payload, event_id, now - 1_000),
                _ => {
                    let mut e = sign_envelope(&alice_key, "alice", "sync", &payload, event_id, now);
                    e.payload.push(0xFF);
                    e
                }
            };

            let bare_res = bare.admit(path, &env, now);
            let obs_res = observed.admit(path, &env, now);
            prop_assert_eq!(obs_res.is_ok(), bare_res.is_ok());
            if let (Err(b_err), Err(o_err)) = (&bare_res, &obs_res) {
                prop_assert_eq!(o_err, b_err);
                expected_rejections += 1;
            }
        }

        let log = observed.log();
        prop_assert_eq!(log.len(), expected_rejections);
        prop_assert!(log.verify_chain().is_ok());
        prop_assert!(verify_chain(log.events()).is_ok());
        let total_counted: u64 = log.counts().values().copied().sum();
        prop_assert_eq!(total_counted, expected_rejections as u64);
        for ev in log.events() {
            prop_assert_eq!(ev.visibility, Visibility::LocalOnly);
        }
    }

    #[test]
    fn prop_b20_dedup_ledger_and_b21_coordinator_agreement(
        origin in any::<[u8; 32]>(),
        nonce in any::<[u8; 32]>(),
        query_digest in any::<[u8; 32]>(),
        scope in prop::collection::vec(any::<u8>(), 1..16),
        local_peer in any::<[u8; 32]>(),
        res_id in any::<[u8; 32]>(),
        body_a in any::<[u8; 32]>(),
        body_b in any::<[u8; 32]>(),
        responder_a in any::<[u8; 32]>(),
        responder_b in any::<[u8; 32]>(),
    ) {
        let now = 5_000_u64;
        let expires_at = now + 600;
        let binding = QueryBinding {
            query_digest,
            scope,
            issued_at: now - 10,
            expires_at,
            initial_max_hops: 3,
        };
        let identity = RequestIdentity::new(origin, nonce, binding.clone());
        prop_assert!(identity.binding_is_valid());
        prop_assert_eq!(identity.id, RequestId::derive(&origin, &nonce, &binding));

        let mut ledger = DedupLedger::new(16, 60);
        let mut coord = RequestCoordinator::new(16);
        let req_bytes = identity.id.0;
        let reservation = [0xAA_u8; 32];

        // Cycle check fires when local_peer is already in path.
        prop_assert_eq!(
            ledger.observe_with_path(&identity, &[local_peer], &local_peer, now),
            Classification::Cycle
        );

        // Fresh observation registers in both B20 and B21.
        prop_assert_eq!(ledger.observe(&identity, now), Classification::New);
        prop_assert_eq!(
            coord.observe(req_bytes, reservation, expires_at, now),
            ShortCircuit::NewWork { reservation }
        );

        // In-flight repeat attaches in both.
        prop_assert_eq!(ledger.observe(&identity, now), Classification::DuplicateInFlight);
        prop_assert_eq!(
            coord.observe(req_bytes, [0xBB_u8; 32], expires_at, now),
            ShortCircuit::Attached {
                reservation,
                attachments: 1,
            }
        );

        // Register results and check conflicting body fails closed.
        let mut results = ResultSet::new();
        prop_assert_eq!(
            results.register(res_id, body_a, responder_a, vec![1, 2, 3]),
            Registration::New
        );
        prop_assert_eq!(
            results.register(res_id, body_a, responder_b, vec![4, 5, 6]),
            Registration::Merged
        );
        if body_b != body_a {
            prop_assert_eq!(
                results.register(res_id, body_b, responder_b, vec![9]),
                Registration::ConflictingBody
            );
            prop_assert_eq!(results.get(&res_id).unwrap().body_digest, body_a);
        }

        let outcome = results.digest();
        prop_assert!(ledger.complete(&identity, outcome).is_ok());
        prop_assert!(coord.complete(req_bytes, reservation, results.clone()).is_ok());

        // Completed repeat short-circuits in both.
        prop_assert_eq!(ledger.observe(&identity, now), Classification::DuplicateCompleted);
        prop_assert_eq!(ledger.cached_outcome(&identity.id), Some(outcome));
        let cached = coord.observe(req_bytes, [0xCC_u8; 32], expires_at, now);
        prop_assert_eq!(cached.clone(), ShortCircuit::Cached { results });

        // Reauthorization denies if any responder is disallowed.
        let denied = cached.reauthorized(|p| *p != responder_a);
        prop_assert_eq!(denied, ShortCircuit::ReauthorizationDenied);

        // At expiry, both return Expired.
        prop_assert_eq!(ledger.observe(&identity, expires_at), Classification::Expired);
        prop_assert_eq!(
            coord.observe(req_bytes, [0xDD_u8; 32], expires_at, expires_at),
            ShortCircuit::Expired
        );
    }

    #[test]
    fn prop_b31_peer_classes_never_bypass_gate_or_escalate(
        class in arb_peer_class(),
        op in arb_operation(),
        dir in arb_direction(),
        sig_ok in any::<bool>(),
        auth_ok in any::<bool>(),
        sem_ok in any::<bool>(),
        scope_ok in any::<bool>(),
        relay_granted in any::<bool>(),
        now in 0_u64..2_000,
        valid_from in 100_u64..500,
        expires_at in 600_u64..1_200,
    ) {
        let gate = GateEvidence {
            signature_valid: sig_ok,
            signer_authorized: auth_ok,
            semantically_valid: sem_ok,
            scope_authorized: scope_ok,
        };
        let mut operations = BTreeSet::new();
        operations.insert(op);

        let policy = PeerPolicy {
            peer_id: "peer-1".to_owned(),
            class,
            operations,
            relay_granted,
            scope: "scope-1".to_owned(),
            policy_version: 1,
            valid_from: Some(valid_from),
            expires_at: Some(expires_at),
        };

        // Production precedence: direction is judged before the peer is
        // looked up, so a mismatched direction denies as WrongDirection
        // for missing, out-of-window, and present policies alike.
        if dir != op.direction() {
            prop_assert_eq!(
                decide(None, op, dir, &gate, now),
                Decision::Deny(DenyReason::WrongDirection)
            );
            prop_assert_eq!(
                decide(Some(&policy), op, dir, &gate, now),
                Decision::Deny(DenyReason::WrongDirection)
            );
            return Ok(());
        }

        // Missing policy always denies as UnknownPeer.
        prop_assert_eq!(
            decide(None, op, dir, &gate, now),
            Decision::Deny(DenyReason::UnknownPeer)
        );

        let decision = decide(Some(&policy), op, dir, &gate, now);

        // Outside validity window or Unknown class -> UnknownPeer.
        if now < valid_from || now >= expires_at || class == PeerClass::Unknown {
            prop_assert_eq!(decision, Decision::Deny(DenyReason::UnknownPeer));
            return Ok(());
        }

        // CompletenessAuthority and CrossTenantAccess are never granted by class.
        if matches!(op, Operation::CompletenessAuthority | Operation::CrossTenantAccess) {
            prop_assert_eq!(decision, Decision::Deny(DenyReason::NotGrantedByClass));
            return Ok(());
        }

        // Inbound AcceptData can NEVER bypass the full gate, even for FullyTrusted.
        if op == Operation::AcceptData && !gate.passed() {
            prop_assert!(matches!(decision, Decision::Deny(_)));
        }

        // Data transfer and relay are checked against the directional class.
        if class == PeerClass::SendOnly && op == Operation::AcceptData {
            prop_assert_eq!(decision, Decision::Deny(DenyReason::ClassForbids));
        }
        if class == PeerClass::AcceptSignedFrom && op == Operation::SendData {
            prop_assert_eq!(decision, Decision::Deny(DenyReason::ClassForbids));
        }
        if op == Operation::QueryRelay {
            let expected = if class == PeerClass::AcceptSignedFrom {
                Decision::Deny(DenyReason::ClassForbids)
            } else if relay_granted {
                Decision::Allow
            } else {
                Decision::Deny(DenyReason::NotGrantedByClass)
            };
            prop_assert_eq!(decision, expected);
        }
    }
}
