//! Property-based tests for `id_sync::federation::slices::b22_loop_inform`.
//!
//! Covers `Notice` preimage/recipient/signature verification round-trips,
//! error rejection paths (`WrongRequest`, `BadSignature`, `EvidenceShape`),
//! and `LoopInformer` direct arrival lifecycle (`Run`, `DuplicateInFlight`,
//! `DuplicateCompleted`, `NotAddressed`, and `set_inform_duplicates` switch).

use ed25519_dalek::SigningKey;
use id_sync::federation::slices::b17_query_grants::OriginQuery;
use id_sync::federation::slices::b20_request_identity::{OutcomeId, PeerKey, QueryBinding};
use id_sync::federation::slices::b22_loop_inform::{
    Arrival, LoopInformer, NOTICE_DOMAIN, Notice, NoticeError, NoticeKind, Refusal, verify_notice,
};
use proptest::prelude::*;

fn signing_key(seed_byte: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed_byte; 32])
}

fn make_query(
    origin_key: &SigningKey,
    nonce_byte: u8,
    scope: Vec<u8>,
    issued_at: u64,
    expires_at: u64,
    max_hops: u32,
) -> OriginQuery {
    let binding = QueryBinding {
        query_digest: [nonce_byte.wrapping_add(17); 32],
        scope,
        issued_at,
        expires_at,
        initial_max_hops: max_hops,
    };
    OriginQuery::sign(origin_key, [nonce_byte; 32], binding)
}

proptest! {
    #[test]
    fn notice_preimage_recipients_and_verify_roundtrip(
        origin_seed in 1u8..64u8,
        reporter_seed in 65u8..128u8,
        sender_seed in prop::option::of(1u8..200u8),
        nonce_byte in any::<u8>(),
        scope in prop::collection::vec(any::<u8>(), 1..=12),
        observed_at in 1u64..=1_000_000u64,
        completed_flag in any::<bool>(),
        outcome_byte in any::<u8>(),
    ) {
        let origin_key = signing_key(origin_seed);
        let reporter_key = signing_key(reporter_seed);
        let query = make_query(&origin_key, nonce_byte, scope, 0, 2_000_000, 4);

        let sender: Option<PeerKey> = sender_seed.map(|s| signing_key(s).verifying_key().to_bytes());
        let kind = if completed_flag {
            NoticeKind::DuplicateCompleted {
                outcome: [outcome_byte; 32],
            }
        } else {
            NoticeKind::DuplicateInFlight
        };

        let mut notice = Notice {
            request_id: query.request_id,
            origin: query.origin,
            reporter: reporter_key.verifying_key().to_bytes(),
            sender,
            kind,
            observed_at,
            evidence: Vec::new(),
            signature: [0; 64],
        };
        notice.sign(&reporter_key);

        // Preimage always starts with NOTICE_DOMAIN.
        prop_assert!(notice.preimage().starts_with(NOTICE_DOMAIN));

        // Recipients always start with origin, and add sender iff distinct from origin.
        let recipients = notice.recipients();
        prop_assert_eq!(recipients.first().copied(), Some(query.origin));
        match sender {
            Some(s) if s != query.origin => {
                prop_assert_eq!(recipients.len(), 2);
                prop_assert_eq!(recipients[1], s);
            }
            _ => {
                prop_assert_eq!(recipients.len(), 1);
            }
        }

        // Valid signed duplicate notice verifies cleanly.
        prop_assert_eq!(verify_notice(&query, &notice), Ok(()));

        // Tampering with observed_at invalidates the signature.
        let mut tampered_time = notice.clone();
        tampered_time.observed_at = tampered_time.observed_at.wrapping_add(1);
        prop_assert_eq!(
            verify_notice(&query, &tampered_time),
            Err(NoticeError::BadSignature)
        );

        // Mismatched request_id yields WrongRequest.
        let mut wrong_req = notice.clone();
        wrong_req.request_id.0[0] ^= 0xFF;
        prop_assert_eq!(
            verify_notice(&query, &wrong_req),
            Err(NoticeError::WrongRequest)
        );

        // Re-signing as Loop with empty evidence yields EvidenceShape.
        let mut empty_loop = notice;
        empty_loop.kind = NoticeKind::Loop;
        empty_loop.sign(&reporter_key);
        prop_assert_eq!(
            verify_notice(&query, &empty_loop),
            Err(NoticeError::EvidenceShape)
        );
    }

    #[test]
    fn loop_informer_direct_arrival_lifecycle_and_rollback_switch(
        origin_seed in 1u8..64u8,
        reporter_seed in 65u8..128u8,
        nonce_byte in any::<u8>(),
        scope in prop::collection::vec(any::<u8>(), 1..=12),
        issued_at in 0u64..=100_000u64,
        ttl in 10u64..=10_000u64,
        outcome_byte in any::<u8>(),
    ) {
        let origin_key = signing_key(origin_seed);
        let reporter_key = signing_key(reporter_seed);
        let expected_peer = reporter_key.verifying_key().to_bytes();
        let expires_at = issued_at + ttl;
        let now = issued_at + 1;
        let query = make_query(&origin_key, nonce_byte, scope, issued_at, expires_at, 3);

        let mut informer = LoopInformer::new(reporter_key, 16, 60);
        prop_assert_eq!(informer.peer(), expected_peer);
        prop_assert!(informer.inform_duplicates());

        // Unaddressed direct arrival is refused with NotAddressed.
        let unaddressed = informer.arrive(&query, &[], false, now);
        prop_assert_eq!(&unaddressed, &Arrival::Refused(Refusal::NotAddressed));
        prop_assert!(!unaddressed.should_run());
        prop_assert_eq!(unaddressed.notice(), None);
        prop_assert_eq!(unaddressed.as_str(), "refused");

        // First addressed arrival runs locally.
        let first = informer.arrive(&query, &[], true, now);
        prop_assert_eq!(&first, &Arrival::Run);
        prop_assert!(first.should_run());
        prop_assert_eq!(first.notice(), None);
        prop_assert_eq!(first.as_str(), "run");

        // Second arrival while in-flight yields DuplicateInFlight with verifiable notice.
        let dup_in_flight = informer.arrive(&query, &[], true, now + 1);
        prop_assert!(!dup_in_flight.should_run());
        prop_assert_eq!(dup_in_flight.as_str(), "duplicate");
        match dup_in_flight {
            Arrival::Duplicate {
                completed: None,
                notice: Some(notice),
            } => {
                prop_assert_eq!(notice.kind, NoticeKind::DuplicateInFlight);
                prop_assert!(!notice.kind.is_loop());
                prop_assert_eq!(notice.kind.as_str(), "duplicate_in_flight");
                prop_assert_eq!(verify_notice(&query, &notice), Ok(()));
            }
            other => {
                return Err(TestCaseError::fail(format!(
                    "expected in-flight duplicate with notice, got {other:?}"
                )));
            }
        }

        // Recording completion causes subsequent duplicate arrivals to carry cached outcome.
        let outcome: OutcomeId = [outcome_byte; 32];
        prop_assert_eq!(informer.complete(&query, outcome), Ok(()));

        let dup_done = informer.arrive(&query, &[], true, now + 2);
        match dup_done {
            Arrival::Duplicate {
                completed: Some(cached),
                notice: Some(notice),
            } => {
                prop_assert_eq!(cached, outcome);
                prop_assert_eq!(notice.kind, NoticeKind::DuplicateCompleted { outcome });
                prop_assert_eq!(notice.kind.as_str(), "duplicate_completed");
                prop_assert_eq!(verify_notice(&query, &notice), Ok(()));
            }
            other => {
                return Err(TestCaseError::fail(format!(
                    "expected completed duplicate with notice, got {other:?}"
                )));
            }
        }

        // Rollback switch suppresses duplicate notices while preserving cached outcome.
        informer.set_inform_duplicates(false);
        prop_assert!(!informer.inform_duplicates());
        let dup_silent = informer.arrive(&query, &[], true, now + 3);
        prop_assert_eq!(
            dup_silent,
            Arrival::Duplicate {
                completed: Some(outcome),
                notice: None,
            }
        );
    }
}
