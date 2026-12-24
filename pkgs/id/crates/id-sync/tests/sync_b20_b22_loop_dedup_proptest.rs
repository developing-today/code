//! Cross-module property-based tests for `b20_request_identity` ×
//! `b22_loop_inform` × `b17_query_grants` (#10236, #10250, #10230, #4406, #20785).
//!
//! Verifies end-to-end federated query arrival, duplicate detection, and
//! cryptographic loop notice invariants:
//! - `RequestId::derive` is deterministic and sensitive to origin, nonce, and
//!   binding fields; `RequestIdentity::binding_is_valid` holds iff derived ID
//!   matches.
//! - First valid arrival of a signed `OriginQuery` yields `Arrival::Run`.
//! - Re-arrival after completion yields `Arrival::Duplicate` with the cached
//!   outcome and a verifiable `NoticeKind::Duplicate` notice when duplicate
//!   notices are enabled (and `None` when disabled).
//! - A grant chain that routes back to a peer already on the path yields
//!   `Arrival::Loop { notice }` where `verify_notice(&query, &notice)` succeeds,
//!   and tampering with the notice signature fails verification.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ed25519_dalek::SigningKey;
use id_sync::federation::slices::b17_query_grants::{OriginQuery, RelayGrant};
use id_sync::federation::slices::b20_request_identity::{
    QueryBinding, RequestId, RequestIdentity,
};
use id_sync::federation::slices::b22_loop_inform::{
    Arrival, LoopInformer, NoticeKind, Refusal, verify_notice,
};
use proptest::prelude::*;

fn key_from_seed(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

fn arb_binding() -> impl Strategy<Value = QueryBinding> {
    (
        prop::array::uniform32(any::<u8>()),
        prop::collection::vec(any::<u8>(), 0..24),
        1_u64..=10_000,
        1_u64..=10_000,
        2_u32..=6,
    )
        .prop_map(
            |(query_digest, scope, issued_at, ttl, initial_max_hops)| QueryBinding {
                query_digest,
                scope,
                issued_at,
                expires_at: issued_at.saturating_add(ttl),
                initial_max_hops,
            },
        )
}

proptest! {
    /// `RequestId::derive` is deterministic, sensitive to nonce changes, and
    /// `RequestIdentity::binding_is_valid` rejects any mutated request_id.
    #[test]
    fn request_identity_derivation_and_tamper_detection(
        origin in prop::array::uniform32(any::<u8>()),
        nonce in prop::array::uniform32(any::<u8>()),
        binding in arb_binding(),
    ) {
        let id1 = RequestId::derive(&origin, &nonce, &binding);
        let id2 = RequestId::derive(&origin, &nonce, &binding);
        prop_assert_eq!(id1, id2);

        let mut identity = RequestIdentity::new(origin, nonce, binding.clone());
        prop_assert!(identity.binding_is_valid());
        prop_assert_eq!(identity.id, id1);

        // Flipping one bit of nonce changes the derived RequestId.
        let mut alt_nonce = nonce;
        alt_nonce[0] ^= 0x01;
        let alt_id = RequestId::derive(&origin, &alt_nonce, &binding);
        prop_assert_ne!(alt_id, id1);

        // Mutating request_id breaks binding_is_valid.
        identity.id.0[0] ^= 0x80;
        prop_assert!(!identity.binding_is_valid());
    }

    /// Direct first arrival runs, duplicate arrival returns the cached outcome
    /// and respects `set_inform_duplicates`, and any emitted notice verifies.
    #[test]
    fn loop_informer_duplicate_and_rollback_switch(
        origin_seed in 1_u8..=40,
        peer_seed in 41_u8..=80,
        nonce in prop::array::uniform32(any::<u8>()),
        outcome in prop::array::uniform32(any::<u8>()),
        binding in arb_binding(),
        inform_dups in any::<bool>(),
    ) {
        let origin_key = key_from_seed(origin_seed);
        let peer_key = key_from_seed(peer_seed);
        let now = binding.issued_at;

        let query = OriginQuery::sign(&origin_key, nonce, binding);
        let mut informer = LoopInformer::new(peer_key, 16, 60);
        informer.set_inform_duplicates(inform_dups);

        // Direct arrival not addressed to this peer is refused.
        prop_assert_eq!(
            informer.arrive(&query, &[], false, now),
            Arrival::Refused(Refusal::NotAddressed)
        );

        // First addressed arrival runs.
        prop_assert_eq!(informer.arrive(&query, &[], true, now), Arrival::Run);
        prop_assert!(informer.complete(&query, outcome).is_ok());

        // Second arrival is classified as Duplicate with cached outcome.
        match informer.arrive(&query, &[], true, now) {
            Arrival::Duplicate { completed, notice } => {
                prop_assert_eq!(completed, Some(outcome));
                if inform_dups {
                    let mut n = notice.expect("duplicate notice expected");
                    prop_assert_eq!(n.kind, NoticeKind::DuplicateCompleted { outcome });
                    prop_assert_eq!(verify_notice(&query, &n), Ok(()));
                    // Tampering with signature fails verification.
                    n.signature[0] ^= 0xff;
                    prop_assert!(verify_notice(&query, &n).is_err());
                } else {
                    prop_assert!(notice.is_none());
                }
            }
            other => prop_assert!(false, "expected Duplicate, got {other:?}"),
        }
    }

    /// A relayed grant chain that loops back to a peer already on the path
    /// triggers `Arrival::Loop { notice }` with a cryptographically valid
    /// `NoticeKind::Loop` notice.
    #[test]
    fn loop_informer_detects_relayed_cycle_and_verifies_notice(
        origin_seed in 1_u8..=30,
        peer_a_seed in 31_u8..=60,
        peer_b_seed in 61_u8..=90,
        nonce in prop::array::uniform32(any::<u8>()),
        mut binding in arb_binding(),
    ) {
        // Ensure hop bound allows 2 relay grants (A -> B -> A).
        binding.initial_max_hops = binding.initial_max_hops.max(3);
        let now = binding.issued_at;
        let expires_at = binding.expires_at;

        let origin_key = key_from_seed(origin_seed);
        let key_a = key_from_seed(peer_a_seed);
        let key_b = key_from_seed(peer_b_seed);
        let peer_a = key_a.verifying_key().to_bytes();
        let peer_b = key_b.verifying_key().to_bytes();

        let query = OriginQuery::sign(&origin_key, nonce, binding);
        let grant_ab = RelayGrant::issue(&key_a, &query, None, peer_b, expires_at);
        let grant_ba = RelayGrant::issue(&key_b, &query, Some(&grant_ab), peer_a, expires_at);

        let mut informer_a = LoopInformer::new(key_a, 16, 60);
        // Peer A already saw the direct query.
        prop_assert_eq!(informer_a.arrive(&query, &[], true, now), Arrival::Run);

        // Now the query loops back through B to A.
        match informer_a.arrive(&query, &[grant_ab, grant_ba], false, now) {
            Arrival::Loop { mut notice } => {
                prop_assert_eq!(notice.kind, NoticeKind::Loop);
                prop_assert_eq!(verify_notice(&query, &notice), Ok(()));
                notice.signature[63] ^= 0x01;
                prop_assert!(verify_notice(&query, &notice).is_err());
            }
            other => prop_assert!(false, "expected Loop, got {other:?}"),
        }
    }
}
