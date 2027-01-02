//! Property-based tests for federation slice `b19_signed_receipt`.

use std::collections::BTreeSet;

use id_sync::federation::slices::b19_signed_receipt::{
    Assertion, PRESENCE_DOMAIN, RECEIPT_DOMAIN, ReceiptBody, ReceiptClaim, SignedReceipt,
    check_presence, presence_response,
};
use id_sync::federation::slices::b32_ingest_gate::payload_digest;
use proptest::prelude::*;

proptest! {
    #[test]
    fn signed_receipt_encode_decode_roundtrips_and_rejects_trailing_bytes(
        receipt_id in any::<[u8; 32]>(),
        payload_digest in any::<[u8; 32]>(),
        signer in "[a-z0-9_-]{1,24}",
        signer_key in any::<[u8; 32]>(),
        recipient_key in any::<[u8; 32]>(),
        scope in "[a-z0-9/_-]{1,24}",
        issued_at in any::<u64>(),
        epoch in any::<u64>(),
        policy_digest in any::<[u8; 32]>(),
        valid_from in any::<u64>(),
        valid_until in any::<u64>(),
        until in any::<u64>(),
        sig_lo in any::<[u8; 32]>(),
        sig_hi in any::<[u8; 32]>(),
        extra_byte in any::<u8>(),
    ) {
        let mut signature = [0u8; 64];
        signature[..32].copy_from_slice(&sig_lo);
        signature[32..].copy_from_slice(&sig_hi);

        let body = ReceiptBody {
            receipt_id,
            claim: ReceiptClaim::RetainedUntil { until },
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
        };
        let receipt = SignedReceipt { body, signature };
        let encoded = receipt.encode();
        let decoded = SignedReceipt::decode(&encoded);
        prop_assert_eq!(decoded, Ok(receipt));

        let mut with_trailing = encoded.clone();
        with_trailing.push(extra_byte);
        prop_assert!(SignedReceipt::decode(&with_trailing).is_err());

        if let Some(truncated) = encoded.get(..encoded.len().saturating_sub(1)) {
            prop_assert!(SignedReceipt::decode(truncated).is_err());
        }
    }

    #[test]
    fn presence_response_matches_check_presence_and_rejects_mismatch(
        challenge in any::<[u8; 32]>(),
        content in proptest::collection::vec(any::<u8>(), 0..128),
        receipt_id in any::<[u8; 32]>(),
    ) {
        let resp = presence_response(&challenge, &content);
        prop_assert_eq!(resp, presence_response(&challenge, &content));

        // `check_presence` binds both the presence response and the
        // payload digest of the same content, so the digest is derived
        // from `content`, not generated independently.
        let body = ReceiptBody {
            receipt_id,
            claim: ReceiptClaim::VerifiedPresent {
                challenge,
                response: resp,
            },
            payload_digest: payload_digest(&content),
            signer: "issuer-a".to_owned(),
            signer_key: [1u8; 32],
            recipient_key: [2u8; 32],
            scope: "scope-a".to_owned(),
            issued_at: 10,
            epoch: 1,
            policy_digest: [3u8; 32],
            valid_from: 10,
            valid_until: 100,
        };
        prop_assert!(check_presence(&body, &content).is_ok());

        let mut wrong_resp = resp;
        wrong_resp[0] ^= 0x01;
        let bad_body = ReceiptBody {
            claim: ReceiptClaim::VerifiedPresent {
                challenge,
                response: wrong_resp,
            },
            ..body.clone()
        };
        prop_assert!(check_presence(&bad_body, &content).is_err());

        // A correct response under a digest that is not the content's
        // digest is likewise refused.
        let mut wrong_digest = body.payload_digest;
        wrong_digest[0] ^= 0x01;
        let bad_digest_body = ReceiptBody {
            payload_digest: wrong_digest,
            ..body
        };
        prop_assert!(check_presence(&bad_digest_body, &content).is_err());
    }
}

#[test]
fn b19_domains_and_assertion_labels_are_stable() {
    assert_eq!(RECEIPT_DOMAIN, b"id-sync/b19-receipt/v1");
    assert_eq!(PRESENCE_DOMAIN, b"id-sync/b19-presence/v1");
    let labels: BTreeSet<&str> = Assertion::ALL.into_iter().map(Assertion::as_str).collect();
    assert_eq!(labels.len(), Assertion::ALL.len());
}
