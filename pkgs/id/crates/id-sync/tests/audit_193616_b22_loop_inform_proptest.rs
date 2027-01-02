//! Property-based audit suite for `id_sync::federation::slices::b22_loop_inform`
//! (Run 135, seed `50314c4d79a974a4`).
//!
//! Covers duplicate in-flight and completed notices, signed loop detection with
//! retained grant-chain evidence, the duplicate-notice rollback switch, refusal
//! paths (`NotAddressed`, `SelfGrant`), and `verify_notice` tamper/shape checks.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use ed25519_dalek::SigningKey;
use id_sync::federation::slices::{
    b17_query_grants::{OriginQuery, RelayGrant},
    b20_request_identity::{DedupError, QueryBinding},
    b22_loop_inform::{
        Arrival, LoopInformer, NOTICE_DOMAIN, NoticeError, NoticeKind, Refusal, verify_notice,
    },
};
use proptest::prelude::*;

const NOW: u64 = 1_000;
const ISSUED_AT: u64 = 500;
const EXPIRES_AT: u64 = 2_000;
const GRANT_EXPIRES_AT: u64 = 1_800;

fn key_from_byte(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

fn make_query(origin: &SigningKey, nonce: [u8; 32], scope: Vec<u8>, max_hops: u32) -> OriginQuery {
    OriginQuery::sign(
        origin,
        nonce,
        QueryBinding {
            query_digest: [0x5Au8; 32],
            scope,
            issued_at: ISSUED_AT,
            expires_at: EXPIRES_AT,
            initial_max_hops: max_hops,
        },
    )
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    #[test]
    fn prop_direct_and_relayed_duplicate_notices_verify(
        origin_seed in 1u8..=40,
        relay_seed in 41u8..=80,
        target_seed in 81u8..=120,
        nonce in any::<[u8; 32]>(),
        scope in prop::collection::vec(any::<u8>(), 1..=24),
        outcome in any::<[u8; 32]>(),
        alt_outcome in any::<[u8; 32]>(),
    ) {
        let origin_key = key_from_byte(origin_seed);
        let relay_key = key_from_byte(relay_seed);
        let target_key = key_from_byte(target_seed);
        let relay_id = relay_key.verifying_key().to_bytes();
        let target_id = target_key.verifying_key().to_bytes();

        let query = make_query(&origin_key, nonce, scope, 4);
        let mut informer = LoopInformer::new(target_key, 32, 60);
        prop_assert_eq!(informer.peer(), target_id);
        prop_assert!(informer.inform_duplicates());

        let first = informer.arrive(&query, &[], true, NOW);
        prop_assert_eq!(first.clone(), Arrival::Run);
        prop_assert!(first.should_run());
        prop_assert!(first.notice().is_none());

        let grant = RelayGrant::issue(&relay_key, &query, None, target_id, GRANT_EXPIRES_AT);
        let second = informer.arrive(&query, std::slice::from_ref(&grant), false, NOW);
        match second {
            Arrival::Duplicate {
                completed: None,
                notice: Some(notice),
            } => {
                prop_assert_eq!(notice.kind, NoticeKind::DuplicateInFlight);
                prop_assert!(!notice.kind.is_loop());
                prop_assert_eq!(notice.sender, Some(relay_id));
                prop_assert_eq!(notice.recipients(), vec![query.origin, relay_id]);
                prop_assert!(notice.evidence.is_empty());
                prop_assert!(notice.preimage().starts_with(NOTICE_DOMAIN));
                prop_assert_eq!(verify_notice(&query, &notice), Ok(()));
            }
            other => {
                prop_assert!(false, "expected in-flight duplicate notice, got {:?}", other);
            }
        }

        prop_assert_eq!(informer.complete(&query, outcome), Ok(()));
        if alt_outcome != outcome {
            prop_assert_eq!(
                informer.complete(&query, alt_outcome),
                Err(DedupError::OutcomeConflict)
            );
        }

        let third = informer.arrive(&query, &[], true, NOW);
        match third {
            Arrival::Duplicate {
                completed: Some(cached),
                notice: Some(notice),
            } => {
                prop_assert_eq!(cached, outcome);
                prop_assert_eq!(notice.kind, NoticeKind::DuplicateCompleted { outcome });
                prop_assert_eq!(notice.sender, None);
                prop_assert_eq!(notice.recipients(), vec![query.origin]);
                prop_assert!(notice.evidence.is_empty());
                prop_assert_eq!(verify_notice(&query, &notice), Ok(()));
            }
            other => {
                prop_assert!(false, "expected completed duplicate notice, got {:?}", other);
            }
        }
    }

    #[test]
    fn prop_loop_detection_emits_verifiable_evidence_even_with_duplicate_rollback(
        origin_seed in 1u8..=40,
        relay_seed in 41u8..=80,
        target_seed in 81u8..=120,
        nonce in any::<[u8; 32]>(),
        scope in prop::collection::vec(any::<u8>(), 1..=24),
        inform_dups in any::<bool>(),
    ) {
        let origin_key = key_from_byte(origin_seed);
        let relay_key = key_from_byte(relay_seed);
        let target_key = key_from_byte(target_seed);
        let relay_id = relay_key.verifying_key().to_bytes();
        let target_id = target_key.verifying_key().to_bytes();

        let query = make_query(&origin_key, nonce, scope, 4);
        let g1 = RelayGrant::issue(&target_key, &query, None, relay_id, GRANT_EXPIRES_AT);
        let g2 = RelayGrant::issue(&relay_key, &query, Some(&g1), target_id, GRANT_EXPIRES_AT);
        let grants = vec![g1, g2];

        let mut informer = LoopInformer::new(target_key, 32, 60);
        informer.set_inform_duplicates(inform_dups);
        prop_assert_eq!(informer.inform_duplicates(), inform_dups);

        let arrival = informer.arrive(&query, &grants, false, NOW);
        prop_assert_eq!(arrival.as_str(), "loop");
        prop_assert!(!arrival.should_run());
        match arrival {
            Arrival::Loop { notice } => {
                prop_assert_eq!(notice.kind, NoticeKind::Loop);
                prop_assert!(notice.kind.is_loop());
                prop_assert_eq!(notice.sender, Some(relay_id));
                prop_assert_eq!(&notice.evidence, &grants);
                prop_assert_eq!(notice.recipients(), vec![query.origin, relay_id]);
                prop_assert_eq!(verify_notice(&query, &notice), Ok(()));
            }
            other => {
                prop_assert!(false, "expected Arrival::Loop, got {:?}", other);
            }
        }
    }

    #[test]
    fn prop_rollback_switch_suppresses_duplicate_notice_without_rerunning(
        origin_seed in 1u8..=40,
        target_seed in 81u8..=120,
        nonce in any::<[u8; 32]>(),
        scope in prop::collection::vec(any::<u8>(), 1..=24),
    ) {
        let origin_key = key_from_byte(origin_seed);
        let target_key = key_from_byte(target_seed);
        let query = make_query(&origin_key, nonce, scope, 4);

        let mut informer = LoopInformer::new(target_key, 32, 60);
        informer.set_inform_duplicates(false);
        prop_assert!(!informer.inform_duplicates());

        prop_assert_eq!(informer.arrive(&query, &[], true, NOW), Arrival::Run);
        let dup = informer.arrive(&query, &[], true, NOW);
        prop_assert_eq!(
            dup,
            Arrival::Duplicate {
                completed: None,
                notice: None,
            }
        );
    }

    #[test]
    fn prop_unaddressed_and_self_grant_refused_without_notice(
        origin_seed in 1u8..=40,
        relay_seed in 41u8..=80,
        target_seed in 81u8..=120,
        other_seed in 121u8..=160,
        nonce in any::<[u8; 32]>(),
    ) {
        let origin_key = key_from_byte(origin_seed);
        let relay_key = key_from_byte(relay_seed);
        let target_key = key_from_byte(target_seed);
        let other_id = key_from_byte(other_seed).verifying_key().to_bytes();
        let target_id = target_key.verifying_key().to_bytes();

        let query = make_query(&origin_key, nonce, b"public".to_vec(), 4);
        let self_grant = RelayGrant::issue(&target_key, &query, None, target_id, GRANT_EXPIRES_AT);
        let wrong_holder = RelayGrant::issue(&relay_key, &query, None, other_id, GRANT_EXPIRES_AT);

        let mut informer = LoopInformer::new(target_key, 32, 60);

        let unaddressed = informer.arrive(&query, &[], false, NOW);
        prop_assert_eq!(unaddressed.clone(), Arrival::Refused(Refusal::NotAddressed));
        prop_assert!(unaddressed.notice().is_none());

        let misdirected = informer.arrive(&query, std::slice::from_ref(&wrong_holder), true, NOW);
        prop_assert_eq!(misdirected.clone(), Arrival::Refused(Refusal::NotAddressed));
        prop_assert!(misdirected.notice().is_none());

        let self_granted = informer.arrive(&query, std::slice::from_ref(&self_grant), false, NOW);
        prop_assert_eq!(self_granted.clone(), Arrival::Refused(Refusal::SelfGrant));
        prop_assert!(self_granted.notice().is_none());
    }

    #[test]
    fn prop_verify_notice_rejects_tamper_wrong_request_and_evidence_shape(
        origin_seed in 1u8..=40,
        relay_seed in 41u8..=80,
        target_seed in 81u8..=120,
        nonce in any::<[u8; 32]>(),
        sig_byte in 0usize..64,
        flip_mask in 1u8..=u8::MAX,
    ) {
        let origin_key = key_from_byte(origin_seed);
        let relay_key = key_from_byte(relay_seed);
        let target_key = key_from_byte(target_seed);
        let relay_id = relay_key.verifying_key().to_bytes();
        let target_id = target_key.verifying_key().to_bytes();

        let query = make_query(&origin_key, nonce, b"public".to_vec(), 4);
        let mut alt_nonce = nonce;
        alt_nonce[0] ^= 0xFF;
        let other_query = make_query(&origin_key, alt_nonce, b"public".to_vec(), 4);

        let g1 = RelayGrant::issue(&target_key, &query, None, relay_id, GRANT_EXPIRES_AT);
        let g2 = RelayGrant::issue(&relay_key, &query, Some(&g1), target_id, GRANT_EXPIRES_AT);
        let grants = vec![g1, g2];

        let mut informer = LoopInformer::new(target_key.clone(), 32, 60);
        let Arrival::Loop { notice } = informer.arrive(&query, &grants, false, NOW) else {
            prop_assert!(false, "expected Arrival::Loop");
            return Ok(());
        };

        prop_assert_eq!(verify_notice(&other_query, &notice), Err(NoticeError::WrongRequest));

        let mut bad_sig = notice.clone();
        bad_sig.signature[sig_byte] ^= flip_mask;
        prop_assert_eq!(verify_notice(&query, &bad_sig), Err(NoticeError::BadSignature));

        let mut empty_loop = notice.clone();
        empty_loop.evidence.clear();
        empty_loop.sign(&target_key);
        prop_assert_eq!(verify_notice(&query, &empty_loop), Err(NoticeError::EvidenceShape));

        let mut bloated_dup = notice;
        bloated_dup.kind = NoticeKind::DuplicateInFlight;
        bloated_dup.sign(&target_key);
        prop_assert_eq!(verify_notice(&query, &bloated_dup), Err(NoticeError::EvidenceShape));
    }
}

// ABI.md drift audit (2027-01-02T17:23:35Z, base 77be6704dde8, model Gemini):
// Pure-Rust proptest suite for id_sync::federation::slices::b22_loop_inform (LoopInformer, verify_notice, Arrival, NoticeKind, Refusal, NoticeError). Zero C/Roc FFI or ABI symbols; no ABI.md drift.
// Verified statically (compiled_by_producer: false); Refs #20792, Refs #20785.
