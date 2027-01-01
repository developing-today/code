//! Property-based invariants for federation slices B29 (receipt contradiction),
//! B31 (directional peer classes), and B32 (mandatory universal ingest gate)
//! (`#10266`, `#10209`, `#10233`, `#9106`, `#4406`, `#20785`).
//!
//! The slice modules are loaded by path matching the crate's slice integration
//! tests (`tests/federation_b29.rs`, `tests/federation_b31.rs`,
//! `tests/federation_b32.rs`).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

#[path = "../src/federation/slices/b05_signer_binding.rs"]
#[allow(dead_code)]
mod b05_signer_binding;

#[path = "../src/federation/slices/b32_ingest_gate.rs"]
#[allow(dead_code)]
mod b32_ingest_gate;

#[path = "../src/federation/slices/b19_signed_receipt.rs"]
#[allow(dead_code)]
mod b19_signed_receipt;

#[path = "../src/federation/slices/b27_claim_log.rs"]
#[allow(dead_code)]
mod b27_claim_log;

#[path = "../src/federation/slices/b29_receipt_contradiction.rs"]
#[allow(dead_code)]
mod b29;

#[path = "../src/federation/slices/b31_peer_classes.rs"]
#[allow(dead_code)]
mod b31;

use std::collections::BTreeSet;

use b29::{CommitmentBody, Contradiction, ContradictionCase, ContradictionCounter, RecipientSet};
use b31::{Decision, DenyReason, Direction, GateEvidence, Operation, PeerClass, PeerPolicy};
use b32_ingest_gate::{
    FreshnessWindow, IngestGate, IngressPath, RejectReason, SignerAuthorization, sign_envelope,
};
use ed25519_dalek::SigningKey;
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

fn arb_gate_evidence() -> impl Strategy<Value = GateEvidence> {
    (any::<bool>(), any::<bool>(), any::<bool>(), any::<bool>()).prop_map(
        |(signature_valid, signer_authorized, semantically_valid, scope_authorized)| GateEvidence {
            signature_valid,
            signer_authorized,
            semantically_valid,
            scope_authorized,
        },
    )
}

fn make_commitment_body(keys: Vec<[u8; 32]>, transfer_id: [u8; 32]) -> CommitmentBody {
    CommitmentBody {
        transfer_id,
        payload_digest: [0xD1; 32],
        recipients: RecipientSet::Exact(keys),
        scope: "sync/default".to_owned(),
        policy_digest: [0x50; 32],
        authorization: [0xA0; 32],
        issued_at: 1_000,
        valid_from: 0,
        valid_until: 20_000,
        retention_policy: [0x72; 32],
        retention_expires: 50_000,
        signer: "node:committer".to_owned(),
        signer_key: [0x11; 32],
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn b29_recipient_set_permutation_and_dedup_invariance(
        mut keys in prop::collection::vec(any::<[u8; 32]>(), 1..=12),
        transfer_id in any::<[u8; 32]>(),
        probe in any::<[u8; 32]>(),
    ) {
        let mut reversed = keys.clone();
        reversed.reverse();

        let mut duplicated = keys.clone();
        duplicated.extend_from_slice(&keys);

        let set_orig = RecipientSet::Exact(keys.clone());
        let set_rev = RecipientSet::Exact(reversed.clone());
        let set_dup = RecipientSet::Exact(duplicated.clone());

        // Merkle root is invariant to key order and duplicates.
        prop_assert_eq!(set_orig.root(), set_rev.root());
        prop_assert_eq!(set_orig.root(), set_dup.root());

        // Commitment canonical bytes are invariant to key order and duplicates.
        let body_orig = make_commitment_body(keys.clone(), transfer_id);
        let body_rev = make_commitment_body(reversed, transfer_id);
        let body_dup = make_commitment_body(duplicated, transfer_id);
        prop_assert_eq!(body_orig.canonical_bytes(), body_rev.canonical_bytes());
        prop_assert_eq!(body_orig.canonical_bytes(), body_dup.canonical_bytes());

        // Exact membership matches set containment.
        let expected = keys.contains(&probe);
        prop_assert_eq!(set_orig.contains(&probe), expected);
        for key in &keys {
            prop_assert!(set_orig.contains(key));
        }

        // Sorting keys preserves root as well.
        keys.sort_unstable();
        prop_assert_eq!(RecipientSet::Exact(keys).root(), set_orig.root());
    }

    #[test]
    fn b29_contradiction_counter_dedup_and_retention_expiry_invariants(
        transfers in prop::collection::vec(any::<[u8; 32]>(), 1..=8),
        now in 1_000u64..=100_000u64,
        threshold in 1u32..=6u32,
    ) {
        let mut counter = ContradictionCounter::new();
        let mut distinct_live = BTreeSet::new();

        for (idx, transfer_id) in transfers.iter().enumerate() {
            let expires = if idx % 2 == 0 {
                now.saturating_add(500)
            } else {
                now.saturating_sub(1)
            };
            let digest = [u8::try_from(idx).unwrap_or(0); 32];
            let finding = Contradiction {
                case: ContradictionCase::NonMemberAdmission,
                transfer_id: *transfer_id,
                payload_digest: digest,
                peer: "node:suspect".to_owned(),
                at: now.saturating_sub(10),
                retention_policy: [0x72; 32],
                retention_expires: expires,
            };

            prop_assert_eq!(finding.is_live(now), now <= expires);

            // Recording the same finding twice must deduplicate to one object.
            counter.record(&finding);
            counter.record(&finding);

            if now <= expires {
                distinct_live.insert((*transfer_id, digest));
            }
        }

        let expected_count = u32::try_from(distinct_live.len()).unwrap_or(u32::MAX);
        prop_assert_eq!(counter.count_attributable("node:suspect", now), expected_count);
        prop_assert_eq!(counter.count_attributable("node:other", now), 0);
        prop_assert_eq!(
            counter.meets_threshold("node:suspect", threshold, now),
            expected_count >= threshold
        );
    }

    #[test]
    fn b31_peer_class_matrix_fail_closed_and_no_gate_bypass(
        class in arb_peer_class(),
        operation in arb_operation(),
        direction in arb_direction(),
        gate in arb_gate_evidence(),
        has_accept in any::<bool>(),
        has_send in any::<bool>(),
        relay_granted in any::<bool>(),
        now in 100u64..=10_000u64,
        in_window in any::<bool>(),
    ) {
        let mut ops = BTreeSet::new();
        if has_accept {
            ops.insert(Operation::AcceptData);
        }
        if has_send {
            ops.insert(Operation::SendData);
        }

        let (valid_from, expires_at) = if in_window {
            (Some(now.saturating_sub(50)), Some(now.saturating_add(50)))
        } else {
            (Some(now.saturating_add(1)), Some(now.saturating_add(100)))
        };

        let policy = PeerPolicy {
            peer_id: "peer-prop".to_owned(),
            class,
            operations: ops,
            relay_granted,
            scope: "scope-prop".to_owned(),
            policy_version: 1,
            valid_from,
            expires_at,
        };

        let decision = b31::decide(Some(&policy), operation, direction, &gate, now);

        // Direction mismatch always takes precedence.
        if direction != operation.direction() {
            prop_assert_eq!(decision, Decision::Deny(DenyReason::WrongDirection));
            return Ok(());
        }

        // Absent policy always yields UnknownPeer for valid direction.
        prop_assert_eq!(
            b31::decide(None, operation, direction, &gate, now),
            Decision::Deny(DenyReason::UnknownPeer)
        );

        // Out-of-window or Unknown class always yields UnknownPeer.
        if !in_window || class == PeerClass::Unknown {
            prop_assert_eq!(decision, Decision::Deny(DenyReason::UnknownPeer));
            return Ok(());
        }

        // CompletenessAuthority and CrossTenantAccess are never allowed by any class.
        if matches!(
            operation,
            Operation::CompletenessAuthority | Operation::CrossTenantAccess
        ) {
            prop_assert_eq!(decision, Decision::Deny(DenyReason::NotGrantedByClass));
            return Ok(());
        }

        // QueryRelay requires both outbound eligibility and a grant.
        if operation == Operation::QueryRelay {
            let expected = if class == PeerClass::AcceptSignedFrom {
                Decision::Deny(DenyReason::ClassForbids)
            } else if relay_granted {
                Decision::Allow
            } else {
                Decision::Deny(DenyReason::NotGrantedByClass)
            };
            prop_assert_eq!(decision, expected);
            return Ok(());
        }

        // Inbound AcceptData never bypasses the gate (even for FullyTrusted)
        // and is forbidden for SendOnly.
        if operation == Operation::AcceptData {
            if class == PeerClass::SendOnly {
                prop_assert_eq!(decision, Decision::Deny(DenyReason::ClassForbids));
            } else if !has_accept {
                prop_assert_eq!(decision, Decision::Deny(DenyReason::NotConfigured));
            } else if !gate.passed() {
                prop_assert_eq!(decision, Decision::Deny(DenyReason::GateNotPassed));
            } else {
                prop_assert_eq!(decision, Decision::Allow);
            }
            return Ok(());
        }

        // Outbound SendData is forbidden for AcceptSignedFrom.
        if operation == Operation::SendData {
            if class == PeerClass::AcceptSignedFrom {
                prop_assert_eq!(decision, Decision::Deny(DenyReason::ClassForbids));
            } else if !has_send {
                prop_assert_eq!(decision, Decision::Deny(DenyReason::NotConfigured));
            } else {
                prop_assert_eq!(decision, Decision::Allow);
            }
        }
    }

    #[test]
    fn b32_ingest_gate_path_invariance_replay_and_freshness_bounds(
        seed in 1u8..=250u8,
        payload in prop::collection::vec(any::<u8>(), 1..=64),
        event_id in any::<[u8; 32]>(),
        issued_at in 5_000u64..=50_000u64,
        max_age in 10u64..=1_000u64,
        max_future_skew in 1u64..=500u64,
        path_idx in 0usize..5usize,
        replay_path_idx in 0usize..5usize,
    ) {
        let signing_key = SigningKey::from_bytes(&[seed; 32]);
        let verifying_key = signing_key.verifying_key().to_bytes();

        let mut scopes = BTreeSet::new();
        scopes.insert("sync/allowed".to_owned());

        let auth = SignerAuthorization {
            identity: "node:alice".to_owned(),
            verifying_key,
            scopes,
        };
        let freshness = FreshnessWindow {
            max_age,
            max_future_skew,
        };

        let env = sign_envelope(
            &signing_key,
            "node:alice",
            "sync/allowed",
            &payload,
            event_id,
            issued_at,
        );

        let path = IngressPath::ALL[path_idx];
        let replay_path = IngressPath::ALL[replay_path_idx];

        // 1. Valid envelope admits once and rejects replay across any ingress path.
        let mut gate = IngestGate::new(vec![auth.clone()], freshness);
        let admitted = gate
            .admit(path, &env, issued_at)
            .expect("valid signed envelope admits");
        prop_assert_eq!(admitted.path, path);
        prop_assert_eq!(gate.admitted_count(), 1);
        prop_assert!(gate.is_admitted(&event_id));
        prop_assert_eq!(gate.admit(replay_path, &env, issued_at), Err(RejectReason::Replay));
        prop_assert_eq!(gate.admitted_count(), 1);

        // 2. Unsigned envelope is rejected on every path without mutating state.
        let mut unsigned = env.clone();
        unsigned.signature = None;
        let mut gate_unsigned = IngestGate::new(vec![auth.clone()], freshness);
        for ingress in IngressPath::ALL {
            prop_assert_eq!(
                gate_unsigned.admit(ingress, &unsigned, issued_at),
                Err(RejectReason::Unsigned)
            );
        }
        prop_assert_eq!(gate_unsigned.admitted_count(), 0);

        // 3. Payload byte mutation breaks digest binding (SemanticInvalid).
        let mut tampered_payload = env.clone();
        tampered_payload.payload[0] ^= 0xff;
        let mut gate_sem = IngestGate::new(vec![auth.clone()], freshness);
        prop_assert_eq!(
            gate_sem.admit(path, &tampered_payload, issued_at),
            Err(RejectReason::SemanticInvalid)
        );
        prop_assert_eq!(gate_sem.admitted_count(), 0);

        // 4. Unauthorized scope fails with NotAuthorized.
        let unauth_env = sign_envelope(
            &signing_key,
            "node:alice",
            "sync/forbidden",
            &payload,
            event_id,
            issued_at,
        );
        let mut gate_scope = IngestGate::new(vec![auth.clone()], freshness);
        prop_assert_eq!(
            gate_scope.admit(path, &unauth_env, issued_at),
            Err(RejectReason::NotAuthorized {
                scope: "sync/forbidden".to_owned(),
            })
        );

        // 5. Stale and FutureSkew boundaries fail closed.
        let mut gate_time = IngestGate::new(vec![auth], freshness);
        let stale_now = issued_at.saturating_add(max_age).saturating_add(1);
        prop_assert_eq!(gate_time.admit(path, &env, stale_now), Err(RejectReason::Stale));

        let future_now = issued_at
            .saturating_sub(max_future_skew)
            .saturating_sub(1);
        if issued_at > future_now.saturating_add(max_future_skew) {
            prop_assert_eq!(
                gate_time.admit(path, &env, future_now),
                Err(RejectReason::FutureSkew)
            );
        }
        prop_assert_eq!(gate_time.admitted_count(), 0);
    }
}
