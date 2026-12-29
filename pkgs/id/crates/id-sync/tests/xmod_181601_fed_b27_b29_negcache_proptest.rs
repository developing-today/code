//! Cross-module property-based tests for `b27_claim_log`, `b29_receipt_contradiction`,
//! and `negative_cache`.
//!
//! Run 38 (`20261223-181601`) — producer-complete, statically audited.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use ed25519_dalek::SigningKey;
use id_sync::federation::slices::b05_signer_binding::BindingRegistry;
use id_sync::federation::slices::b27_claim_log::{
    ClaimLog, EventBody, EventKind, SignedEvent, sign_event,
};
use id_sync::federation::slices::b29_receipt_contradiction::{
    CommitmentBody, RecipientSet, sign_commitment, verify_commitment,
};
use id_sync::negative_cache::{MAX_NEGATIVE_CACHE_BYTES, NegativeResolutionCache};
use proptest::prelude::*;

proptest! {
    #[test]
    fn b27_claim_log_sign_encode_decode_append_and_reputation_neutrality(
        author_seed in any::<[u8; 32]>(),
        event_id in any::<[u8; 32]>(),
        reply_id in any::<[u8; 32]>(),
        policy_digest in any::<[u8; 32]>(),
        statement in prop::collection::vec(any::<u8>(), 1..128),
        reply_stmt in prop::collection::vec(any::<u8>(), 1..128),
        issued_at in 1_000u64..50_000,
    ) {
        prop_assume!(event_id != reply_id);
        let key = SigningKey::from_bytes(&author_seed);
        let author_key = key.verifying_key().to_bytes();

        let mut bindings = BindingRegistry::new();
        bindings.bind("srv-a", author_key).expect("bind author");

        let claim_body = EventBody {
            event_id,
            kind: EventKind::Claim,
            author: "srv-a".to_owned(),
            author_key,
            subject: "srv-b".to_owned(),
            in_reply_to: None,
            statement,
            issued_at,
            policy_digest,
            expires_at: issued_at + 600,
        };
        let signed = sign_event(&claim_body, &key);
        let wire = signed.encode();
        let decoded = SignedEvent::decode(&wire).expect("decode signed claim");
        prop_assert_eq!(decoded, signed);

        let mut log = ClaimLog::new();
        prop_assert!(log.is_empty());
        let id = log.append(&bindings, &wire).expect("append claim");
        prop_assert_eq!(id, event_id);
        prop_assert_eq!(log.len(), 1);
        prop_assert!(log.get(&event_id).is_some());

        // Append a valid reply targeting the claim.
        let reply_body = EventBody {
            event_id: reply_id,
            kind: EventKind::Reply,
            author: "srv-a".to_owned(),
            author_key,
            subject: "srv-b".to_owned(),
            in_reply_to: Some(event_id),
            statement: reply_stmt,
            issued_at: issued_at + 1,
            policy_digest,
            expires_at: issued_at + 601,
        };
        let signed_reply = sign_event(&reply_body, &key);
        log.append(&bindings, &signed_reply.encode()).expect("append reply");
        prop_assert_eq!(log.len(), 2);

        // Evidence is strictly reputation-neutral.
        for ev in log.evidence() {
            prop_assert!(!ev.alters_reputation_score());
            prop_assert_eq!(ev.reputation_delta(), 0);
        }
    }

    #[test]
    fn b29_recipient_set_order_invariance_and_commitment_verify(
        signer_seed in any::<[u8; 32]>(),
        transfer_id in any::<[u8; 32]>(),
        payload_digest in any::<[u8; 32]>(),
        policy_digest in any::<[u8; 32]>(),
        authorization in any::<[u8; 32]>(),
        retention_policy in any::<[u8; 32]>(),
        mut recipients in prop::collection::vec(any::<[u8; 32]>(), 1..8),
        now in 1_000u64..50_000,
    ) {
        let key = SigningKey::from_bytes(&signer_seed);
        let signer_key = key.verifying_key().to_bytes();
        let mut bindings = BindingRegistry::new();
        bindings.bind("issuer-1", signer_key).expect("bind issuer");

        let set_fwd = RecipientSet::Exact(recipients.clone());
        recipients.reverse();
        let set_rev = RecipientSet::Exact(recipients.clone());
        prop_assert_eq!(set_fwd.root(), set_rev.root());
        for rk in &recipients {
            prop_assert!(set_fwd.contains(rk));
            prop_assert!(set_rev.contains(rk));
        }

        let body = CommitmentBody {
            transfer_id,
            payload_digest,
            recipients: set_fwd,
            scope: "scope-x".to_owned(),
            policy_digest,
            authorization,
            issued_at: now,
            valid_from: now,
            valid_until: now + 300,
            retention_policy,
            retention_expires: now + 600,
            signer: "issuer-1".to_owned(),
            signer_key,
        };
        let signed = sign_commitment(&body, &key);
        let verified = verify_commitment(&bindings, &signed, now + 10)
            .expect("valid commitment verifies");
        prop_assert_eq!(verified.commitment.body, body);
    }

    #[test]
    fn negative_resolution_cache_ttl_expiry_and_size_bound(
        keys in prop::collection::vec(any::<[u8; 32]>(), 1..20),
        now in 1_000u64..100_000,
        ttl in 1u64..600,
    ) {
        let mut cache = NegativeResolutionCache::new();
        for k in &keys {
            cache.insert(*k, now, ttl);
            prop_assert!(cache.payload_bytes() <= MAX_NEGATIVE_CACHE_BYTES);
        }
        // Within TTL, every inserted key is present.
        for k in &keys {
            prop_assert!(cache.contains(k, now + ttl.saturating_sub(1)));
        }
        // Strictly past TTL, every key has expired.
        for k in &keys {
            prop_assert!(!cache.contains(k, now + ttl + 1));
        }
    }
}
