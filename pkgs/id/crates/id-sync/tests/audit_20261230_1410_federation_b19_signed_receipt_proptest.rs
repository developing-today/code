//! Property-based tests for `id_sync::federation::slices::b19_signed_receipt`.
//!
//! Covers `SignedReceipt` canonical wire codec round-trips and rejection paths
//! (`Malformed`, `UnknownAssertion`), `ReceiptBody::is_valid_at` interval
//! boundaries, and `presence_response`/`check_presence` challenge binding.

use id_sync::federation::slices::b19_signed_receipt::{
    Assertion, RECEIPT_DOMAIN, ReceiptBody, ReceiptClaim, ReceiptError, SignedReceipt,
    check_presence, presence_response,
};
use id_sync::federation::slices::b32_ingest_gate::payload_digest;
use proptest::prelude::*;

fn arb_claim() -> impl Strategy<Value = ReceiptClaim> {
    prop_oneof![
        Just(ReceiptClaim::Accepted),
        (1u64..=10_000_000u64).prop_map(|until| ReceiptClaim::RetainedUntil { until }),
        (any::<[u8; 32]>(), any::<[u8; 32]>()).prop_map(|(challenge, response)| {
            ReceiptClaim::VerifiedPresent {
                challenge,
                response,
            }
        }),
    ]
}

proptest! {
    #[test]
    fn signed_receipt_encode_decode_roundtrip_and_rejects_corruption(
        receipt_id in any::<[u8; 32]>(),
        claim in arb_claim(),
        payload_dig in any::<[u8; 32]>(),
        signer in "[a-z0-9_-]{1,12}",
        signer_key in any::<[u8; 32]>(),
        recipient_key in any::<[u8; 32]>(),
        scope in "[a-z0-9_-]{1,12}",
        issued_at in 0u64..=1_000_000u64,
        epoch in 0u64..=1_000u64,
        policy_digest in any::<[u8; 32]>(),
        valid_from in 0u64..=1_000_000u64,
        valid_span in 0u64..=1_000_000u64,
        now in 0u64..=2_000_000u64,
        sig_byte in any::<u8>(),
        trailing in prop::collection::vec(any::<u8>(), 1..=8),
        domain_flip_idx in 0usize..RECEIPT_DOMAIN.len(),
        unknown_tag in 4u8..=255u8,
    ) {
        let valid_until = valid_from.saturating_add(valid_span);
        let body = ReceiptBody {
            receipt_id,
            claim,
            payload_digest: payload_dig,
            signer,
            signer_key,
            recipient_key,
            scope,
            issued_at,
            epoch,
            policy_digest,
            valid_from,
            valid_until,
        };

        prop_assert!(Assertion::ALL.contains(&body.claim.assertion()));
        prop_assert!(!body.claim.assertion().as_str().is_empty());
        prop_assert!(body.canonical_bytes().starts_with(RECEIPT_DOMAIN));
        prop_assert_eq!(
            body.is_valid_at(now),
            now >= valid_from && now <= valid_until
        );

        let receipt = SignedReceipt {
            body,
            signature: [sig_byte; 64],
        };
        let encoded = receipt.encode();

        // 1. Canonical round-trip succeeds.
        prop_assert_eq!(SignedReceipt::decode(&encoded), Ok(receipt));

        // 2. Trailing bytes are rejected as Malformed.
        let mut with_trailing = encoded.clone();
        with_trailing.extend_from_slice(&trailing);
        prop_assert_eq!(SignedReceipt::decode(&with_trailing), Err(ReceiptError::Malformed));

        // 3. Truncated wire bytes are rejected as Malformed.
        prop_assert_eq!(
            SignedReceipt::decode(&encoded[..encoded.len() - 1]),
            Err(ReceiptError::Malformed)
        );

        // 4. Corrupted domain prefix is rejected as Malformed.
        let mut bad_domain = encoded.clone();
        bad_domain[domain_flip_idx] ^= 0xFF;
        prop_assert_eq!(SignedReceipt::decode(&bad_domain), Err(ReceiptError::Malformed));

        // 5. Unknown assertion tag (at RECEIPT_DOMAIN.len() + 32) yields UnknownAssertion.
        let tag_offset = RECEIPT_DOMAIN.len() + 32;
        let mut bad_tag = encoded;
        bad_tag[tag_offset] = unknown_tag;
        prop_assert_eq!(
            SignedReceipt::decode(&bad_tag),
            Err(ReceiptError::UnknownAssertion(unknown_tag))
        );
    }

    #[test]
    fn presence_response_and_check_presence_bind_challenge_and_content(
        challenge in any::<[u8; 32]>(),
        content in prop::collection::vec(any::<u8>(), 0..=64),
        extra_byte in any::<u8>(),
        flip_idx in 0usize..32usize,
    ) {
        let resp = presence_response(&challenge, &content);
        prop_assert_eq!(resp, presence_response(&challenge, &content));

        let body = ReceiptBody {
            receipt_id: [1u8; 32],
            claim: ReceiptClaim::VerifiedPresent {
                challenge,
                response: resp,
            },
            payload_digest: payload_digest(&content),
            signer: "peer-a".to_string(),
            signer_key: [2u8; 32],
            recipient_key: [3u8; 32],
            scope: "fleet-1".to_string(),
            issued_at: 100,
            epoch: 1,
            policy_digest: [4u8; 32],
            valid_from: 100,
            valid_until: 200,
        };

        // Exact content and response verify.
        prop_assert_eq!(check_presence(&body, &content), Ok(()));

        // Altered content fails with PresenceMismatch.
        let mut altered_content = content.clone();
        altered_content.push(extra_byte);
        prop_assert_eq!(
            check_presence(&body, &altered_content),
            Err(ReceiptError::PresenceMismatch)
        );

        // Corrupted response digest fails with PresenceMismatch.
        let mut bad_resp = resp;
        bad_resp[flip_idx] ^= 0xFF;
        let mut bad_body = body.clone();
        bad_body.claim = ReceiptClaim::VerifiedPresent {
            challenge,
            response: bad_resp,
        };
        prop_assert_eq!(
            check_presence(&bad_body, &content),
            Err(ReceiptError::PresenceMismatch)
        );

        // Non-VerifiedPresent claim fails with PresenceMismatch.
        let mut accepted_body = body;
        accepted_body.claim = ReceiptClaim::Accepted;
        prop_assert_eq!(
            check_presence(&accepted_body, &content),
            Err(ReceiptError::PresenceMismatch)
        );
    }
}
