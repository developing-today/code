#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! Cross-module property-based tests for `federation::slices::b20_request_identity`
//! and `registry_query` (Run 48).
//!
//! Covers default-feature invariants:
//! - `b20_request_identity::QueryBinding`, `RequestId::derive`, `RequestIdentity::binding_is_valid`,
//!   and `DedupLedger` ingress classification (`New`, `DuplicateInFlight`, `DuplicateCompleted`,
//!   `Replay`, `Expired`, `LedgerFull`), `complete`, `cached_outcome`, and `prune`
//! - `registry_query::staleness_bound`, `list_freshness`, `fresh_search`, and `attributed_search`

use ed25519_dalek::SigningKey;
use id_sync::announcement::{
    Announcement, MAX_LIFETIME_SECONDS, Occupancy, SignedAnnouncement, Subject, Visibility,
};
use id_sync::federation::slices::b20_request_identity::{
    Classification, DedupError, DedupLedger, QueryBinding, RequestId, RequestIdentity,
};
use id_sync::registry::{RegistryEntry, RegistryList, SignedRegistryList};
use id_sync::registry_query::{attributed_search, fresh_search, list_freshness, staleness_bound};
use proptest::prelude::*;

fn signed_list(
    reg_key: &SigningKey,
    published_at: u64,
    seq: u64,
    entries: Vec<RegistryEntry>,
) -> SignedRegistryList {
    let list = RegistryList {
        registry_key: reg_key.verifying_key().to_bytes(),
        policy: "open".to_owned(),
        seq,
        published_at,
        entries,
        tombstones: Vec::new(),
    };
    SignedRegistryList::sign(reg_key, list).unwrap()
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn request_identity_derivation_and_dedup_ledger_lifecycle(
        origin in any::<[u8; 32]>(),
        nonce in any::<[u8; 32]>(),
        query_digest in any::<[u8; 32]>(),
        scope in prop::collection::vec(any::<u8>(), 0..=24),
        outcome_a in any::<[u8; 32]>(),
        outcome_b in any::<[u8; 32]>(),
        issued_at in 100u64..=100_000u64,
        ttl in 10u64..=1_000u64,
        grace in 1u64..=100u64,
    ) {
        let expires_at = issued_at + ttl;
        let binding = QueryBinding {
            query_digest,
            scope: scope.clone(),
            issued_at,
            expires_at,
            initial_max_hops: 3,
        };
        let id_a = RequestId::derive(&origin, &nonce, &binding);
        let id_b = RequestId::derive(&origin, &nonce, &binding);
        prop_assert_eq!(id_a, id_b);

        let identity = RequestIdentity::new(origin, nonce, binding.clone());
        prop_assert!(identity.binding_is_valid());
        prop_assert_eq!(identity.id, id_a);

        // Mutated id breaks binding_is_valid.
        let mut forged = identity.clone();
        forged.id.0[0] ^= 0xFF;
        prop_assert!(!forged.binding_is_valid());

        let mut ledger = DedupLedger::new(4, grace);
        prop_assert!(ledger.is_empty());

        // First observation -> New; repeat -> DuplicateInFlight.
        prop_assert_eq!(ledger.observe(&identity, issued_at), Classification::New);
        prop_assert_eq!(ledger.len(), 1);
        prop_assert_eq!(ledger.observe(&identity, issued_at + 1), Classification::DuplicateInFlight);

        // Same origin + nonce with a different binding -> Replay.
        let mut alt_binding = binding;
        alt_binding.initial_max_hops = 4;
        let replay_identity = RequestIdentity::new(origin, nonce, alt_binding);
        prop_assert_eq!(ledger.observe(&replay_identity, issued_at + 1), Classification::Replay);

        // Complete -> DuplicateCompleted and cached outcome stands.
        prop_assert!(ledger.complete(&identity, outcome_a).is_ok());
        prop_assert_eq!(ledger.cached_outcome(&identity.id), Some(outcome_a));
        prop_assert_eq!(ledger.observe(&identity, issued_at + 2), Classification::DuplicateCompleted);
        if outcome_b != outcome_a {
            prop_assert_eq!(ledger.complete(&identity, outcome_b), Err(DedupError::OutcomeConflict));
        }

        // At/past expiry -> Expired, and prune removes once past expires_at + grace.
        prop_assert_eq!(ledger.observe(&identity, expires_at), Classification::Expired);
        prop_assert_eq!(ledger.prune(expires_at + grace), 1);
        prop_assert!(ledger.is_empty());
    }

    #[test]
    fn dedup_ledger_enforces_capacity_when_full(
        origin in any::<[u8; 32]>(),
        nonce1 in any::<[u8; 32]>(),
        nonce2 in any::<[u8; 32]>(),
    ) {
        prop_assume!(nonce1 != nonce2);
        let binding = QueryBinding {
            query_digest: [0x11; 32],
            scope: b"s".to_vec(),
            issued_at: 100,
            expires_at: 200,
            initial_max_hops: 2,
        };
        let mut ledger = DedupLedger::new(1, 10);
        let id1 = RequestIdentity::new(origin, nonce1, binding.clone());
        let id2 = RequestIdentity::new(origin, nonce2, binding);
        prop_assert_eq!(ledger.observe(&id1, 110), Classification::New);
        prop_assert_eq!(ledger.observe(&id2, 110), Classification::LedgerFull);
        prop_assert_eq!(ledger.len(), 1);
    }

    #[test]
    fn registry_query_staleness_bound_and_fresh_search_invariants(
        reg_secret in any::<[u8; 32]>(),
        world_secret in any::<[u8; 32]>(),
        node_secret in any::<[u8; 32]>(),
        published_at in 1_700_000_000u64..=1_750_000_000u64,
        lifetime in 60u64..=86_400u64,
        age_ok in 0u64..=60u64,
        age_over in 1u64..=1_000u64,
    ) {
        let reg_key = SigningKey::from_bytes(&reg_secret);
        let world_key = SigningKey::from_bytes(&world_secret);
        let world_id = world_key.verifying_key().to_bytes();
        let mut node_id = SigningKey::from_bytes(&node_secret).verifying_key().to_bytes();
        if node_id == world_id {
            node_id[0] ^= 0xFF;
        }

        // Empty list uses MAX_LIFETIME_SECONDS as its staleness bound.
        let empty = signed_list(&reg_key, published_at, 1, Vec::new());
        prop_assert_eq!(staleness_bound(&empty.list), MAX_LIFETIME_SECONDS);
        prop_assert!(list_freshness(&empty, published_at + MAX_LIFETIME_SECONDS).is_ok());
        prop_assert!(list_freshness(&empty, published_at + MAX_LIFETIME_SECONDS + 1).is_err());

        let ann = Announcement {
            world_id,
            name: "alpha".to_owned(),
            description: "world".to_owned(),
            subject: Subject::Endpoint { node_id, relay: None },
            occupancy: Occupancy::HasRoom,
            tags: vec!["pbt".to_owned()],
            visibility: Visibility::Listed,
            issued_at: published_at,
            expires_at: published_at + lifetime,
            seq: 1,
            facts_hash: None,
        };
        let signed_ann = SignedAnnouncement::sign(&world_key, ann).unwrap();
        let entry = RegistryEntry {
            announcement: signed_ann,
            included_at: published_at,
            registry_seq: 1,
        };
        let populated = signed_list(&reg_key, published_at, 1, vec![entry]);
        prop_assert_eq!(staleness_bound(&populated.list), lifetime);

        let now_fresh = published_at + age_ok.min(lifetime - 1);
        let fresh_meta = list_freshness(&populated, now_fresh).unwrap();
        prop_assert_eq!(fresh_meta.copy_age, now_fresh - published_at);

        let now_stale = published_at + lifetime + age_over;
        let stale_err = list_freshness(&populated, now_stale).unwrap_err();
        prop_assert_eq!(stale_err.bound, lifetime);
        prop_assert_eq!(stale_err.list.copy_age, lifetime + age_over);

        let fs = fresh_search(&[&populated], now_fresh);
        prop_assert_eq!(fs.lists.len(), 1);
        prop_assert!(fs.refused.is_empty());
        prop_assert_eq!(fs.rows.len(), 1);
        prop_assert_eq!(fs.rows[0].listed_by(), vec![reg_key.verifying_key().to_bytes()]);
        prop_assert_eq!(fs.rows[0].freshness(now_fresh).age, now_fresh - published_at);

        let attr_rows = attributed_search(&[&populated], now_fresh);
        prop_assert_eq!(attr_rows.len(), 1);
        prop_assert_eq!(attr_rows[0].shown.announcement.announcement.world_id, world_id);
    }
}
