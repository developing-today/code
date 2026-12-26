//! Run 52 cross-module property tests for `discovery_client`, `discovery_resolver`,
//! and `listing` (Refs #4406).

#![allow(clippy::unwrap_used, clippy::expect_used)]

use ed25519_dalek::SigningKey;
use id_sync::announcement::{Announcement, Occupancy, SignedAnnouncement, Subject, Visibility};
use id_sync::discovery_client::{
    ClientDiscoveryConfig, direct_connections_allowed, pkarr_publishable, registry_listable,
};
use id_sync::discovery_resolver::{Layer, Offer, Outcome, arbitrate};
use id_sync::listing::{
    ListingFacts, ListingRefusal, ListingSource, ListingSubject, verify_listing,
};
use proptest::prelude::*;

fn make_signed(
    key: &SigningKey,
    subject: Subject,
    visibility: Visibility,
    issued_at: u64,
    lifetime: u64,
    seq: u64,
    facts_hash: Option<[u8; 32]>,
) -> SignedAnnouncement {
    let ann = Announcement {
        world_id: key.verifying_key().to_bytes(),
        name: "world".to_owned(),
        description: "desc".to_owned(),
        subject,
        occupancy: Occupancy::HasRoom,
        tags: vec![],
        visibility,
        issued_at,
        expires_at: issued_at + lifetime,
        seq,
        facts_hash,
    };
    SignedAnnouncement::sign(key, ann).expect("valid announcement signs")
}

proptest! {
    #[test]
    fn discovery_client_subscription_and_visibility_invariants(
        keys in prop::collection::vec(any::<[u8; 32]>(), 0..=12),
        remove_idx in 0usize..12usize,
        relay_required in any::<bool>(),
    ) {
        let mut cfg = ClientDiscoveryConfig::fresh_self_host();
        prop_assert!(cfg.subscribed_registries.is_empty());
        prop_assert!(!cfg.relay_required);
        prop_assert!(!cfg.facts_required);
        prop_assert_eq!(direct_connections_allowed(relay_required), !relay_required);

        // Visibility table: private (None) is never publishable or listable.
        prop_assert!(!pkarr_publishable(None));
        prop_assert!(!registry_listable(None));
        prop_assert!(pkarr_publishable(Some(Visibility::Unlisted)));
        prop_assert!(!registry_listable(Some(Visibility::Unlisted)));
        prop_assert!(pkarr_publishable(Some(Visibility::Listed)));
        prop_assert!(registry_listable(Some(Visibility::Listed)));

        for k in &keys {
            cfg.subscribe(*k);
            prop_assert!(cfg.is_subscribed(k));
        }
        // Duplicate subscriptions are ignored: all entries are unique.
        let mut unique = keys.clone();
        unique.sort_unstable();
        unique.dedup();
        prop_assert_eq!(cfg.subscribed_registries.len(), unique.len());

        if !keys.is_empty() {
            let target = keys[remove_idx % keys.len()];
            cfg.unsubscribe(&target);
            prop_assert!(!cfg.is_subscribed(&target));
        }
    }

    #[test]
    fn arbitrate_picks_highest_seq_and_breaks_ties_by_layer_order(
        key_seed in any::<[u8; 32]>(),
        reg_key in any::<[u8; 32]>(),
        seq_invite in 1u64..500u64,
        seq_pkarr in 1u64..500u64,
        seq_reg in 1u64..500u64,
    ) {
        let key = SigningKey::from_bytes(&key_seed);
        let world_id = key.verifying_key().to_bytes();
        let now = 10_000u64;

        let ann_invite = make_signed(&key, Subject::Program { content_hash: [1u8; 32] }, Visibility::Listed, 9_000, 5_000, seq_invite, None);
        let ann_pkarr = make_signed(&key, Subject::Program { content_hash: [2u8; 32] }, Visibility::Listed, 9_000, 5_000, seq_pkarr, None);
        let ann_reg = make_signed(&key, Subject::Program { content_hash: [3u8; 32] }, Visibility::Listed, 9_000, 5_000, seq_reg, None);

        // Pass offers in scrambled order; arbitrate sorts by Layer order (Invite < Pkarr < Registry).
        let offers = vec![
            (Layer::Registry(reg_key), Offer::Announcement(ann_reg)),
            (Layer::Pkarr, Offer::Announcement(ann_pkarr)),
            (Layer::Invite, Offer::Announcement(ann_invite)),
        ];
        let res = arbitrate(&world_id, offers, now).expect("valid offers resolve");
        let max_seq = seq_invite.max(seq_pkarr).max(seq_reg);
        prop_assert_eq!(res.announcement.announcement.seq, max_seq);

        let expected_layer = if seq_invite == max_seq {
            Layer::Invite
        } else if seq_pkarr == max_seq {
            Layer::Pkarr
        } else {
            Layer::Registry(reg_key)
        };
        prop_assert_eq!(res.layer, expected_layer);
        prop_assert_eq!(res.considered.len(), 3);
        let chosen_count = res
            .considered
            .iter()
            .filter(|(_, o)| *o == Outcome::Chosen)
            .count();
        prop_assert_eq!(chosen_count, 1);
    }

    #[test]
    fn verify_listing_enforces_visibility_expiry_and_facts_binding(
        key_seed in any::<[u8; 32]>(),
        node_or_hash in any::<[u8; 32]>(),
        is_world in any::<bool>(),
        is_listed in any::<bool>(),
        from_registry in any::<bool>(),
        has_facts_hash in any::<bool>(),
        expired in any::<bool>(),
    ) {
        let key = SigningKey::from_bytes(&key_seed);
        let subject = if is_world {
            Subject::Endpoint { node_id: node_or_hash, relay: None }
        } else {
            Subject::Program { content_hash: node_or_hash }
        };
        let visibility = if is_listed { Visibility::Listed } else { Visibility::Unlisted };
        let facts_hash = has_facts_hash.then_some([0xAAu8; 32]);
        let signed = make_signed(&key, subject, visibility, 1_000, 500, 1, facts_hash);
        let source = if from_registry { ListingSource::Registry } else { ListingSource::Direct };
        let now = if expired { 1_500 } else { 1_200 };

        let res = verify_listing(&signed, None, source, now);
        if expired {
            prop_assert!(matches!(res, Err(ListingRefusal::Announcement(_))));
        } else if from_registry && !is_listed {
            prop_assert_eq!(res, Err(ListingRefusal::UnlistedInRegistry));
        } else if has_facts_hash && !is_world {
            prop_assert_eq!(res, Err(ListingRefusal::FactsOnApp));
        } else if has_facts_hash {
            prop_assert_eq!(res, Err(ListingRefusal::FactsMissing));
        } else {
            let listing = res.expect("unbound valid listing verifies");
            prop_assert_eq!(listing.world_id(), key.verifying_key().to_bytes());
            prop_assert_eq!(listing.facts.clone(), ListingFacts::Unbound);
            prop_assert!(listing.operator().is_none());
            if is_world {
                prop_assert_eq!(listing.subject, ListingSubject::World { node_id: node_or_hash });
            } else {
                prop_assert_eq!(listing.subject, ListingSubject::App { content_hash: node_or_hash });
            }
        }
    }
}
