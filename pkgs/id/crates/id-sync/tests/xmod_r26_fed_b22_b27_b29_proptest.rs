//! Cross-module property-based tests for `b22_loop_inform`, `b27_claim_log`,
//! and `b29_receipt_contradiction` (Run 26).
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ed25519_dalek::SigningKey;
use id_sync::federation::slices::b22_loop_inform::{LoopInformer, NOTICE_DOMAIN};
use id_sync::federation::slices::b27_claim_log::{
    CLAIM_DOMAIN, EventBody, EventKind, SignedEvent, sign_event,
};
use id_sync::federation::slices::b29_receipt_contradiction::{
    COMMITMENT_DOMAIN, CommitmentBody, RecipientSet, sign_commitment,
};
use proptest::prelude::*;

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    /// `b27_claim_log::SignedEvent` wire encoding round-trips identically for
    /// arbitrary valid claim bodies, and `EventBody::canonical_bytes` is deterministic.
    #[test]
    fn claim_log_signed_event_encode_decode_round_trip(
        signer_seed in any::<[u8; 32]>(),
        event_id in any::<[u8; 32]>(),
        policy_digest in any::<[u8; 32]>(),
        author in "[a-z0-9_-]{1,20}",
        subject in "[a-z0-9_-]{1,20}",
        statement in prop::collection::vec(any::<u8>(), 1..128),
        issued_at in 1_000_u64..1_000_000_u64,
        ttl in 1_u64..100_000_u64,
    ) {
        let key = SigningKey::from_bytes(&signer_seed);
        let body = EventBody {
            event_id,
            kind: EventKind::Claim,
            author,
            author_key: key.verifying_key().to_bytes(),
            subject,
            in_reply_to: None,
            statement,
            issued_at,
            policy_digest,
            expires_at: issued_at + ttl,
        };
        prop_assert_eq!(body.canonical_bytes(), body.canonical_bytes());

        let signed = sign_event(&body, &key);
        let wire = signed.encode();
        let decoded = SignedEvent::decode(&wire).unwrap();
        prop_assert_eq!(decoded, signed);
    }

    /// `b29_receipt_contradiction::RecipientSet::Exact` produces the same Merkle
    /// root regardless of input key ordering, and `contains` matches exact membership.
    #[test]
    fn recipient_set_merkle_root_is_order_invariant(
        keys in prop::collection::vec(any::<[u8; 32]>(), 1..=8),
        probe in any::<[u8; 32]>(),
    ) {
        let forward = RecipientSet::Exact(keys.clone());
        let mut reversed_keys = keys.clone();
        reversed_keys.reverse();
        let reversed = RecipientSet::Exact(reversed_keys);

        prop_assert_eq!(forward.root(), reversed.root());
        prop_assert_eq!(forward.contains(&probe), keys.contains(&probe));
        for k in &keys {
            prop_assert!(forward.contains(k));
        }
    }

    /// `LoopInformer::peer` matches its signing key's verifying bytes, domain
    /// separators across B22/B27/B29 are pairwise distinct, and `CommitmentBody`
    /// signing is deterministic.
    #[test]
    fn b22_b27_b29_domains_and_commitment_determinism(
        signer_seed in any::<[u8; 32]>(),
        transfer_id in any::<[u8; 32]>(),
        payload_digest in any::<[u8; 32]>(),
        policy_digest in any::<[u8; 32]>(),
        auth in any::<[u8; 32]>(),
        recipient in any::<[u8; 32]>(),
    ) {
        prop_assert_ne!(NOTICE_DOMAIN, CLAIM_DOMAIN);
        prop_assert_ne!(CLAIM_DOMAIN, COMMITMENT_DOMAIN);
        prop_assert_ne!(NOTICE_DOMAIN, COMMITMENT_DOMAIN);

        let key = SigningKey::from_bytes(&signer_seed);
        let vk = key.verifying_key().to_bytes();
        let informer = LoopInformer::new(key.clone(), 32, 60);
        prop_assert_eq!(informer.peer(), vk);

        let body = CommitmentBody {
            transfer_id,
            payload_digest,
            recipients: RecipientSet::Exact(vec![recipient]),
            scope: "world.sync".to_owned(),
            policy_digest,
            authorization: auth,
            issued_at: 1_000,
            valid_from: 1_000,
            valid_until: 2_000,
            retention_policy: policy_digest,
            retention_expires: 10_000,
            signer: "relay-a".to_owned(),
            signer_key: vk,
        };
        let c1 = sign_commitment(&body, &key);
        let c2 = sign_commitment(&body, &key);
        prop_assert_eq!(c1, c2);
    }
}
