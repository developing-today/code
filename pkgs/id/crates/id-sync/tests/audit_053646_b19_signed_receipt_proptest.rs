//! Property-based tests for `federation::slices::b19_signed_receipt`.
//!
//! Run 97 (`id-sync-audit-053646-b19-signed-receipt-v1`) — strictly additive
//! invariants for `SignedReceipt` wire encode/decode, `ReceiptBody` validity
//! intervals and canonical bytes, `presence_response` / `check_presence`, and
//! `Holding::StoredUnverified` non-admission.
//! Refs #10250, Refs #4406, Refs #25105.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_sync::federation::slices::b19_signed_receipt::{
    Assertion, Holding, InventoryObservation, PRESENCE_DOMAIN, RECEIPT_DOMAIN, ReceiptBody,
    ReceiptClaim, ReceiptError, SignedReceipt, check_presence, presence_response,
};
use id_sync::federation::slices::b32_ingest_gate::payload_digest;
use proptest::prelude::*;

fn bytes32(seed: u8) -> [u8; 32] {
    let mut out = [0u8; 32];
    out[0] = seed;
    out[31] = seed.wrapping_mul(29).wrapping_add(11);
    out
}

fn sig64(seed: u8) -> [u8; 64] {
    let mut out = [0u8; 64];
    out[0] = seed;
    out[63] = seed.wrapping_mul(13).wrapping_add(5);
    out
}

fn arb_claim() -> impl Strategy<Value = ReceiptClaim> {
    prop_oneof![
        Just(ReceiptClaim::Accepted),
        any::<u64>().prop_map(|until| ReceiptClaim::RetainedUntil { until }),
        (any::<u8>(), any::<u8>()).prop_map(|(c, r)| ReceiptClaim::VerifiedPresent {
            challenge: bytes32(c),
            response: bytes32(r),
        }),
    ]
}

fn arb_body() -> impl Strategy<Value = ReceiptBody> {
    (
        any::<u8>(),
        arb_claim(),
        any::<u8>(),
        "[a-z0-9_-]{1,16}",
        any::<u8>(),
        any::<u8>(),
        "[a-z0-9/._-]{1,16}",
        0u64..100_000u64,
        any::<u64>(),
        any::<u8>(),
        0u64..50_000u64,
        0u64..50_000u64,
    )
        .prop_map(
            |(rid, claim, pd, signer, sk, rk, scope, issued_at, epoch, pol, vf, span)| {
                ReceiptBody {
                    receipt_id: bytes32(rid),
                    claim,
                    payload_digest: bytes32(pd),
                    signer,
                    signer_key: bytes32(sk),
                    recipient_key: bytes32(rk),
                    scope,
                    issued_at,
                    epoch,
                    policy_digest: bytes32(pol),
                    valid_from: vf,
                    valid_until: vf.saturating_add(span),
                }
            },
        )
}

proptest! {
    #[test]
    fn signed_receipt_wire_roundtrip_and_malformed_rejection(
        body in arb_body(),
        sig_seed in any::<u8>(),
        extra_byte in any::<u8>(),
        unknown_tag in 4u8..=255u8,
    ) {
        prop_assert_eq!(RECEIPT_DOMAIN, b"id-sync/b19-receipt/v1");
        prop_assert_eq!(PRESENCE_DOMAIN, b"id-sync/b19-presence/v1");

        let receipt = SignedReceipt {
            body: body.clone(),
            signature: sig64(sig_seed),
        };
        let encoded = receipt.encode();
        prop_assert!(encoded.starts_with(RECEIPT_DOMAIN));

        let decoded = SignedReceipt::decode(&encoded).unwrap();
        prop_assert_eq!(&decoded, &receipt);
        prop_assert_eq!(decoded.body.claim.assertion(), body.claim.assertion());

        // Trailing bytes are rejected as Malformed
        let mut with_trailing = encoded.clone();
        with_trailing.push(extra_byte);
        prop_assert_eq!(SignedReceipt::decode(&with_trailing), Err(ReceiptError::Malformed));

        // Truncated wire bytes are rejected
        let truncated = &encoded[..encoded.len() - 1];
        prop_assert!(SignedReceipt::decode(truncated).is_err());

        // Unknown assertion tag right after RECEIPT_DOMAIN || receipt_id(32) is rejected
        let tag_offset = RECEIPT_DOMAIN.len() + 32;
        let mut bad_tag = encoded;
        bad_tag[tag_offset] = unknown_tag;
        prop_assert_eq!(
            SignedReceipt::decode(&bad_tag),
            Err(ReceiptError::UnknownAssertion(unknown_tag))
        );
    }

    #[test]
    fn receipt_body_validity_interval_and_canonical_sensitivity(
        body in arb_body(),
        probe in 0u64..120_000u64,
    ) {
        let expected_valid = probe >= body.valid_from && probe <= body.valid_until;
        prop_assert_eq!(body.is_valid_at(probe), expected_valid);
        prop_assert!(body.is_valid_at(body.valid_from));
        prop_assert!(body.is_valid_at(body.valid_until));

        let c1 = body.canonical_bytes();
        let c2 = body.canonical_bytes();
        prop_assert_eq!(&c1, &c2);

        let mut mutated = body;
        mutated.epoch = mutated.epoch.wrapping_add(1);
        prop_assert_ne!(c1, mutated.canonical_bytes());
    }

    #[test]
    fn presence_response_and_check_presence_invariants(
        challenge_seed in any::<u8>(),
        other_challenge_seed in any::<u8>(),
        content in prop::collection::vec(any::<u8>(), 0..=128),
        extra in any::<u8>(),
    ) {
        let challenge = bytes32(challenge_seed);
        let resp1 = presence_response(&challenge, &content);
        let resp2 = presence_response(&challenge, &content);
        prop_assert_eq!(resp1, resp2);

        if challenge_seed != other_challenge_seed {
            let other_challenge = bytes32(other_challenge_seed);
            prop_assert_ne!(resp1, presence_response(&other_challenge, &content));
        }

        let body = ReceiptBody {
            receipt_id: bytes32(1),
            claim: ReceiptClaim::VerifiedPresent {
                challenge,
                response: resp1,
            },
            payload_digest: payload_digest(&content),
            signer: "issuer-a".to_string(),
            signer_key: bytes32(2),
            recipient_key: bytes32(3),
            scope: "world/alpha".to_string(),
            issued_at: 10,
            epoch: 1,
            policy_digest: bytes32(4),
            valid_from: 10,
            valid_until: 100,
        };
        prop_assert_eq!(check_presence(&body, &content), Ok(()));

        // Mutated content fails check_presence
        let mut wrong_content = content;
        wrong_content.push(extra);
        prop_assert_eq!(check_presence(&body, &wrong_content), Err(ReceiptError::PresenceMismatch));

        // Non-VerifiedPresent claim fails check_presence
        let mut accepted_body = body;
        accepted_body.claim = ReceiptClaim::Accepted;
        prop_assert_eq!(
            check_presence(&accepted_body, &wrong_content),
            Err(ReceiptError::PresenceMismatch)
        );
    }

    #[test]
    fn holding_stored_unverified_never_admits_content(
        digest_seed in any::<u8>(),
        observed_at in any::<u64>(),
        location in "[a-z0-9/_.-]{1,24}",
    ) {
        let obs = InventoryObservation {
            payload_digest: bytes32(digest_seed),
            observed_at,
            location,
        };
        let holding = Holding::StoredUnverified(obs);
        prop_assert!(!holding.admits_content());
        prop_assert_eq!(Assertion::ALL.len(), 3);
        prop_assert_eq!(Assertion::Accepted.as_str(), "accepted");
        prop_assert_eq!(Assertion::RetainedUntil.as_str(), "retained_until");
        prop_assert_eq!(Assertion::VerifiedPresent.as_str(), "verified_present");
    }
}
