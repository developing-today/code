#![allow(clippy::unwrap_used, clippy::expect_used)]

//! Property-based audit tests for [`id_sync::federation::slices::b22_loop_inform`] (Run 120).
//!
//! Covers `LoopInformer` direct and relayed arrival classification (`Run`,
//! `Duplicate`, `Loop`, `Refused`), signed duplicate and loop `Notice`
//! verification via `verify_notice`, rollback switch (`set_inform_duplicates`),
//! tamper/shape/wrong-request rejection, and zero-notice refusal invariants.
//!
//! Refs #10230, #9110.
//!
//! ABI boundary: pure Rust property-based audit test; defines no `extern`
//! FFI exports, host shims, or Roc platform bindings. Audited against
//! `pkgs/id/examples/roc-world/ABI.md`, `pkgs/id/examples/roc-world/platform.roc`,
//! `pkgs/id/examples/roc-web-wasm/ABI.md`, `pkgs/id/examples/roc-web-wasm/platform.roc`,
//! and `pkgs/id/examples/roc-stdio/platform.roc` (zero FFI/binding drift).

use ed25519_dalek::SigningKey;
use id_sync::federation::slices::b17_query_grants::{OriginQuery, RelayGrant};
use id_sync::federation::slices::b20_request_identity::QueryBinding;
use id_sync::federation::slices::b22_loop_inform::{
    Arrival, LoopInformer, NoticeError, NoticeKind, Refusal, verify_notice,
};
use proptest::prelude::*;

fn make_query(
    origin_key: &SigningKey,
    nonce: [u8; 32],
    query_digest: [u8; 32],
    issued_at: u64,
    ttl: u64,
    max_hops: u32,
) -> OriginQuery {
    let binding = QueryBinding {
        query_digest,
        scope: b"scope/audit".to_vec(),
        issued_at,
        expires_at: issued_at + ttl,
        initial_max_hops: max_hops,
    };
    OriginQuery::sign(origin_key, nonce, binding)
}

proptest! {
    #[test]
    fn duplicate_notices_verify_and_respect_rollback_switch(
        origin_seed in any::<[u8; 32]>(),
        peer_a_seed in any::<[u8; 32]>(),
        relay_seed in any::<[u8; 32]>(),
        nonce in any::<[u8; 32]>(),
        q_digest in any::<[u8; 32]>(),
        outcome in any::<[u8; 32]>(),
        issued_at in 0u64..10_000,
        ttl in 10u64..5_000,
    ) {
        let origin_key = SigningKey::from_bytes(&origin_seed);
        let peer_a_key = SigningKey::from_bytes(&peer_a_seed);
        let relay_key = SigningKey::from_bytes(&relay_seed);
        let peer_a = peer_a_key.verifying_key().to_bytes();
        let relay_pk = relay_key.verifying_key().to_bytes();
        let origin_pk = origin_key.verifying_key().to_bytes();
        prop_assume!(peer_a != relay_pk && peer_a != origin_pk && relay_pk != origin_pk);

        let query = make_query(&origin_key, nonce, q_digest, issued_at, ttl, 4);
        let now = issued_at + 1;
        let mut informer = LoopInformer::new(peer_a_key, 16, 60);

        // First direct arrival runs.
        let first = informer.arrive(&query, &[], true, now);
        prop_assert_eq!(first.clone(), Arrival::Run);
        prop_assert!(first.should_run());
        prop_assert!(first.notice().is_none());

        // Second arrival via relay while in-flight emits a verifiable DuplicateInFlight notice.
        let grant = RelayGrant::issue(&relay_key, &query, None, peer_a, issued_at + ttl);
        let dup_in_flight = informer.arrive(&query, &[grant.clone()], false, now + 1);
        match dup_in_flight {
            Arrival::Duplicate {
                completed: None,
                notice: Some(ref notice),
            } => {
                prop_assert_eq!(notice.kind, NoticeKind::DuplicateInFlight);
                prop_assert!(notice.evidence.is_empty());
                prop_assert_eq!(notice.recipients(), vec![origin_pk, relay_pk]);
                prop_assert_eq!(verify_notice(&query, notice), Ok(()));
            }
            other => {
                return Err(TestCaseError::fail(format!(
                    "expected in-flight Duplicate with notice, got {other:?}"
                )));
            }
        }

        // Complete the request, then re-deliver -> DuplicateCompleted carrying cached outcome.
        informer.complete(&query, outcome).unwrap();
        let dup_done = informer.arrive(&query, &[], true, now + 2);
        match dup_done {
            Arrival::Duplicate {
                completed: Some(got_outcome),
                notice: Some(ref notice),
            } => {
                prop_assert_eq!(got_outcome, outcome);
                prop_assert_eq!(notice.kind, NoticeKind::DuplicateCompleted { outcome });
                prop_assert_eq!(notice.recipients(), vec![origin_pk]);
                prop_assert_eq!(verify_notice(&query, notice), Ok(()));
            }
            other => {
                return Err(TestCaseError::fail(format!(
                    "expected completed Duplicate with notice, got {other:?}"
                )));
            }
        }

        // Rollback switch suppresses duplicate notices without re-running the query.
        informer.set_inform_duplicates(false);
        prop_assert!(!informer.inform_duplicates());
        let silent_dup = informer.arrive(&query, &[grant], false, now + 3);
        prop_assert_eq!(
            silent_dup,
            Arrival::Duplicate {
                completed: Some(outcome),
                notice: None,
            }
        );
    }

    #[test]
    fn signed_loop_detection_emits_verifiable_evidence_and_rejects_tampering(
        origin_seed in any::<[u8; 32]>(),
        peer_a_seed in any::<[u8; 32]>(),
        peer_b_seed in any::<[u8; 32]>(),
        nonce in any::<[u8; 32]>(),
        other_nonce in any::<[u8; 32]>(),
        q_digest in any::<[u8; 32]>(),
        issued_at in 0u64..10_000,
        ttl in 10u64..5_000,
        flip_idx in 0usize..64,
    ) {
        prop_assume!(nonce != other_nonce);
        let origin_key = SigningKey::from_bytes(&origin_seed);
        let peer_a_key = SigningKey::from_bytes(&peer_a_seed);
        let peer_b_key = SigningKey::from_bytes(&peer_b_seed);
        let origin_pk = origin_key.verifying_key().to_bytes();
        let peer_a = peer_a_key.verifying_key().to_bytes();
        let peer_b = peer_b_key.verifying_key().to_bytes();
        prop_assume!(peer_a != peer_b && peer_a != origin_pk && peer_b != origin_pk);

        let query = make_query(&origin_key, nonce, q_digest, issued_at, ttl, 4);
        let other_query = make_query(&origin_key, other_nonce, q_digest, issued_at, ttl, 4);
        let now = issued_at + 1;

        // Build cycle: Origin -> A -> B -> A.
        let g1 = RelayGrant::issue(&peer_a_key, &query, None, peer_b, issued_at + ttl);
        let g2 = RelayGrant::issue(&peer_b_key, &query, Some(&g1), peer_a, issued_at + ttl);

        // Even with duplicate notices turned off, loops are always reported.
        let mut informer_a = LoopInformer::new(peer_a_key, 16, 60);
        informer_a.set_inform_duplicates(false);
        let arrival = informer_a.arrive(&query, &[g1, g2], false, now);
        let notice = match arrival {
            Arrival::Loop { notice } => notice,
            other => {
                return Err(TestCaseError::fail(format!("expected Loop, got {other:?}")));
            }
        };

        prop_assert!(notice.kind.is_loop());
        prop_assert_eq!(notice.evidence.len(), 2);
        prop_assert_eq!(notice.recipients(), vec![origin_pk, peer_b]);
        prop_assert_eq!(verify_notice(&query, &notice), Ok(()));

        // Wrong query -> WrongRequest.
        prop_assert_eq!(verify_notice(&other_query, &notice), Err(NoticeError::WrongRequest));

        // Signature bit flip -> BadSignature.
        let mut bad_sig = notice.clone();
        bad_sig.signature[flip_idx] ^= 0x01;
        prop_assert_eq!(verify_notice(&query, &bad_sig), Err(NoticeError::BadSignature));

        // Stripping evidence from a signed loop notice -> EvidenceShape (after re-sign).
        let mut empty_ev = notice;
        empty_ev.evidence.clear();
        empty_ev.sign(&SigningKey::from_bytes(&peer_a_seed));
        prop_assert_eq!(verify_notice(&query, &empty_ev), Err(NoticeError::EvidenceShape));
    }

    #[test]
    fn refused_arrivals_never_run_and_emit_no_notice(
        origin_seed in any::<[u8; 32]>(),
        peer_a_seed in any::<[u8; 32]>(),
        peer_b_seed in any::<[u8; 32]>(),
        nonce in any::<[u8; 32]>(),
        q_digest in any::<[u8; 32]>(),
        issued_at in 0u64..10_000,
        ttl in 10u64..5_000,
    ) {
        let origin_key = SigningKey::from_bytes(&origin_seed);
        let peer_a_key = SigningKey::from_bytes(&peer_a_seed);
        let peer_b_key = SigningKey::from_bytes(&peer_b_seed);
        let peer_a = peer_a_key.verifying_key().to_bytes();
        let peer_b = peer_b_key.verifying_key().to_bytes();
        prop_assume!(peer_a != peer_b);

        let query = make_query(&origin_key, nonce, q_digest, issued_at, ttl, 4);
        let mut informer_a = LoopInformer::new(SigningKey::from_bytes(&peer_a_seed), 16, 60);

        // Unaddressed direct arrival -> NotAddressed.
        let unaddressed = informer_a.arrive(&query, &[], false, issued_at + 1);
        prop_assert_eq!(unaddressed.clone(), Arrival::Refused(Refusal::NotAddressed));
        prop_assert!(unaddressed.notice().is_none());

        // Self-grant A -> A -> SelfGrant.
        let self_grant = RelayGrant::issue(&peer_a_key, &query, None, peer_a, issued_at + ttl);
        let self_res = informer_a.arrive(&query, &[self_grant], false, issued_at + 1);
        prop_assert_eq!(self_res.clone(), Arrival::Refused(Refusal::SelfGrant));
        prop_assert!(self_res.notice().is_none());

        // Grant addressed to B arriving at A -> NotAddressed.
        let for_b = RelayGrant::issue(&peer_b_key, &query, None, peer_b, issued_at + ttl);
        let wrong_holder = informer_a.arrive(&query, &[for_b], false, issued_at + 1);
        prop_assert_eq!(wrong_holder.clone(), Arrival::Refused(Refusal::NotAddressed));
        prop_assert!(wrong_holder.notice().is_none());

        // Expired query -> Refused(Chain(_)).
        let expired = informer_a.arrive(&query, &[], true, issued_at + ttl);
        prop_assert!(matches!(expired, Arrival::Refused(Refusal::Chain(_))));
        prop_assert!(expired.notice().is_none());
    }
}
