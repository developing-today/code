//! Property-based tests for `id_sync::federation::slices::b19_signed_receipt`
//! (Refs #10250, Refs #9110).
//!
//! Covers canonical wire round-trips, trailing-byte and truncation rejection,
//! unknown assertion tags (including unrepresentable `stored_unverified`),
//! validity-window interval checks, and presence challenge verification.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_sync::federation::slices::b19_signed_receipt::{
    Assertion, RECEIPT_DOMAIN, ReceiptBody, ReceiptClaim, ReceiptError, SignedReceipt,
    check_presence, presence_response,
};
use id_sync::federation::slices::b32_ingest_gate::payload_digest;
use proptest::prelude::*;

fn claim_strategy() -> impl Strategy<Value = ReceiptClaim> {
    prop_oneof![
        Just(ReceiptClaim::Accepted),
        any::<u64>().prop_map(|until| ReceiptClaim::RetainedUntil { until }),
        (any::<[u8; 32]>(), any::<[u8; 32]>()).prop_map(|(challenge, response)| {
            ReceiptClaim::VerifiedPresent {
                challenge,
                response,
            }
        }),
    ]
}

fn body_strategy() -> impl Strategy<Value = ReceiptBody> {
    (
        any::<[u8; 32]>(),
        claim_strategy(),
        any::<[u8; 32]>(),
        "[a-zA-Z0-9._-]{0,24}",
        any::<[u8; 32]>(),
        any::<[u8; 32]>(),
        "[a-zA-Z0-9/_-]{0,24}",
        any::<u64>(),
        any::<u64>(),
        any::<[u8; 32]>(),
        any::<u64>(),
        any::<u64>(),
    )
        .prop_map(
            |(
                receipt_id,
                claim,
                payload_digest,
                signer,
                signer_key,
                recipient_key,
                scope,
                issued_at,
                epoch,
                policy_digest,
                valid_from,
                valid_until,
            )| ReceiptBody {
                receipt_id,
                claim,
                payload_digest,
                signer,
                signer_key,
                recipient_key,
                scope,
                issued_at,
                epoch,
                policy_digest,
                valid_from,
                valid_until,
            },
        )
}

fn sig_strategy() -> impl Strategy<Value = [u8; 64]> {
    prop::collection::vec(any::<u8>(), 64).prop_map(|v| {
        let mut out = [0u8; 64];
        out.copy_from_slice(&v);
        out
    })
}

proptest! {
    #[test]
    fn prop_signed_receipt_encode_decode_roundtrip(
        body in body_strategy(),
        signature in sig_strategy(),
    ) {
        let receipt = SignedReceipt { body, signature };
        let encoded = receipt.encode();
        let decoded = SignedReceipt::decode(&encoded).unwrap();
        prop_assert_eq!(decoded, receipt);
    }

    #[test]
    fn prop_decode_rejects_trailing_bytes_and_truncation(
        body in body_strategy(),
        signature in sig_strategy(),
        extra in prop::collection::vec(any::<u8>(), 1..16),
        cut in 1usize..64,
    ) {
        let receipt = SignedReceipt { body, signature };
        let encoded = receipt.encode();

        let mut extended = encoded.clone();
        extended.extend_from_slice(&extra);
        prop_assert_eq!(SignedReceipt::decode(&extended), Err(ReceiptError::Malformed));

        let trunc_len = encoded.len().saturating_sub(cut);
        prop_assert_eq!(
            SignedReceipt::decode(&encoded[..trunc_len]),
            Err(ReceiptError::Malformed)
        );
    }

    #[test]
    fn prop_decode_rejects_unknown_assertion_tag(
        body in body_strategy(),
        signature in sig_strategy(),
        bad_tag in prop_oneof![Just(0u8), 4u8..=255u8],
    ) {
        let receipt = SignedReceipt { body, signature };
        let mut encoded = receipt.encode();
        let tag_offset = RECEIPT_DOMAIN.len().saturating_add(32);
        if let Some(slot) = encoded.get_mut(tag_offset) {
            *slot = bad_tag;
        }
        prop_assert_eq!(
            SignedReceipt::decode(&encoded),
            Err(ReceiptError::UnknownAssertion(bad_tag))
        );
    }

    #[test]
    fn prop_receipt_body_is_valid_at_matches_closed_interval(
        body in body_strategy(),
        now in any::<u64>(),
    ) {
        let expected = now >= body.valid_from && now <= body.valid_until;
        prop_assert_eq!(body.is_valid_at(now), expected);
    }

    #[test]
    fn prop_presence_response_matches_check_presence(
        challenge in any::<[u8; 32]>(),
        content in prop::collection::vec(any::<u8>(), 0..128),
        flip_idx in 0usize..32,
        flip_mask in 1u8..=255u8,
    ) {
        let digest = payload_digest(&content);
        let response = presence_response(&challenge, &content);
        let body = ReceiptBody {
            receipt_id: [1u8; 32],
            claim: ReceiptClaim::VerifiedPresent {
                challenge,
                response,
            },
            payload_digest: digest,
            signer: "signer".to_owned(),
            signer_key: [2u8; 32],
            recipient_key: [3u8; 32],
            scope: "scope".to_owned(),
            issued_at: 1,
            epoch: 1,
            policy_digest: [4u8; 32],
            valid_from: 1,
            valid_until: 10,
        };
        prop_assert_eq!(check_presence(&body, &content), Ok(()));

        let mut bad_response = response;
        if let Some(slot) = bad_response.get_mut(flip_idx) {
            *slot ^= flip_mask;
        }
        let mut tampered = body.clone();
        tampered.claim = ReceiptClaim::VerifiedPresent {
            challenge,
            response: bad_response,
        };
        prop_assert_eq!(
            check_presence(&tampered, &content),
            Err(ReceiptError::PresenceMismatch)
        );

        let mut accepted = body;
        accepted.claim = ReceiptClaim::Accepted;
        prop_assert_eq!(
            check_presence(&accepted, &content),
            Err(ReceiptError::PresenceMismatch)
        );
    }

    #[test]
    fn prop_decode_rejects_bad_domain_prefix(
        raw in prop::collection::vec(any::<u8>(), 0..64),
    ) {
        prop_assume!(!raw.starts_with(RECEIPT_DOMAIN));
        prop_assert_eq!(SignedReceipt::decode(&raw), Err(ReceiptError::Malformed));
    }
}

#[test]
fn assertion_all_names_are_distinct() {
    let names: Vec<&str> = Assertion::ALL.iter().map(|a| a.as_str()).collect();
    assert_eq!(names, ["accepted", "retained_until", "verified_present"]);
}
