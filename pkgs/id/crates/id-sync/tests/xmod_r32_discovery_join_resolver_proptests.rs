//! Property-based tests for `discovery_join` and `discovery_resolver`
//! (Run 32, Rank 3 `2c00298bae0a8654`).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ed25519_dalek::SigningKey;
use id_caps::declaration::ProviderIdentity;
use id_caps::world_facts::{
    FACTS_HASH_ALGORITHM, PersistencePolicy, SignedWorldFacts, WORLD_FACTS_FORMAT_VERSION,
    WorldFacts,
};
use id_sync::announcement::{Announcement, Occupancy, SignedAnnouncement, Subject, Visibility};
use id_sync::discovery_client::{ClientDiscoveryConfig, RELAY_REQUIRED_DISCLOSURE};
use id_sync::discovery_join::{
    DIRECT_DISCLOSURE, FACTS_ABSENT_DISCLOSURE, FACTS_MISMATCH_DISCLOSURE,
    FACTS_VERIFIED_DISCLOSURE, FactsState, JoinRoute, facts_state, route_for,
};
use id_sync::discovery_resolver::{
    Layer, Offer, Outcome, arbitrate, registry_offer, search, search_filtered,
};
use id_sync::registry::Registry;
use proptest::prelude::*;

const NOW: u64 = 1_763_500_000;

fn make_announcement(
    key: &SigningKey,
    name: &str,
    seq: u64,
    occupancy: Occupancy,
    visibility: Visibility,
    expires_at: u64,
    facts_hash: Option<[u8; 32]>,
) -> SignedAnnouncement {
    SignedAnnouncement::sign(
        key,
        Announcement {
            world_id: key.verifying_key().to_bytes(),
            name: name.to_owned(),
            description: "proptest world".to_owned(),
            subject: Subject::Endpoint {
                node_id: [9u8; 32],
                relay: Some("https://relay.example".to_owned()),
            },
            occupancy,
            tags: vec!["coop".to_owned()],
            visibility,
            issued_at: NOW - 60,
            expires_at,
            seq,
            facts_hash,
        },
    )
    .expect("announcement signs")
}

fn make_facts(op_seed: [u8; 32], world_name: &str) -> SignedWorldFacts {
    let key = SigningKey::from_bytes(&op_seed);
    SignedWorldFacts::sign(
        WorldFacts {
            format_version: WORLD_FACTS_FORMAT_VERSION,
            hash_algorithm: FACTS_HASH_ALGORITHM.to_owned(),
            world: world_name.to_owned(),
            operator: ProviderIdentity::from_verifying_key(&key.verifying_key()),
            epoch: 1,
            ruleset: "standard".to_owned(),
            exercised_capabilities: vec!["chat".to_owned()],
            persistence_policy: PersistencePolicy::LocalDurable,
            platform_digest: "00".repeat(32),
            issued_at: NOW - 60,
            expires_at: None,
        },
        &key,
    )
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    #[test]
    fn route_for_enforces_relay_required_and_disclosures(
        relay_required in any::<bool>(),
        relay_opt in proptest::option::of("https://[a-z]{3,12}\\.example"),
    ) {
        let mut config = ClientDiscoveryConfig::fresh_self_host();
        config.relay_required = relay_required;

        match (relay_required, relay_opt.as_deref()) {
            (true, None) => {
                prop_assert!(route_for(&config, None).is_err());
            }
            (true, Some(r)) => {
                let route = route_for(&config, Some(r)).expect("relay-only route succeeds");
                prop_assert_eq!(route.clone(), JoinRoute::RelayOnly { relay: r.to_owned() });
                prop_assert!(!route.opens_direct());
                prop_assert_eq!(route.disclosure(), RELAY_REQUIRED_DISCLOSURE);
            }
            (false, maybe_r) => {
                let route = route_for(&config, maybe_r).expect("direct-allowed route succeeds");
                prop_assert_eq!(
                    route.clone(),
                    JoinRoute::DirectAllowed {
                        relay: maybe_r.map(str::to_owned),
                    }
                );
                prop_assert!(route.opens_direct());
                prop_assert_eq!(route.disclosure(), DIRECT_DISCLOSURE);
            }
        }
    }

    #[test]
    fn facts_state_verifies_matching_hash_and_rejects_tampered_or_unbound(
        world_seed in any::<[u8; 32]>(),
        op_seed in any::<[u8; 32]>(),
        world_name in "[A-Za-z0-9]{1,20}",
    ) {
        let wkey = SigningKey::from_bytes(&world_seed);
        let facts = make_facts(op_seed, &world_name);
        let digest = facts.facts.digest_bytes();

        let bound_ann = make_announcement(
            &wkey,
            &world_name,
            1,
            Occupancy::HasRoom,
            Visibility::Listed,
            NOW + 3_600,
            Some(digest),
        );

        // Absent when no facts supplied.
        let absent = facts_state(&bound_ann.announcement, None);
        prop_assert_eq!(absent.clone(), FactsState::Absent);
        prop_assert!(!absent.is_verified());
        prop_assert_eq!(absent.disclosure(), FACTS_ABSENT_DISCLOSURE);

        // Verified when digest matches and operator signature verifies.
        let verified = facts_state(&bound_ann.announcement, Some(&facts));
        prop_assert!(verified.is_verified());
        prop_assert_eq!(verified.disclosure(), FACTS_VERIFIED_DISCLOSURE);

        // Mismatched when operator signature is corrupted.
        let mut forged = facts.clone();
        forged.signature[0] ^= 0xff;
        let bad_sig = facts_state(&bound_ann.announcement, Some(&forged));
        prop_assert!(!bad_sig.is_verified());
        prop_assert_eq!(bad_sig.disclosure(), FACTS_MISMATCH_DISCLOSURE);

        // Mismatched when announcement binds no facts_hash.
        let unbound_ann = make_announcement(
            &wkey,
            &world_name,
            2,
            Occupancy::HasRoom,
            Visibility::Listed,
            NOW + 3_600,
            None,
        );
        let unbound = facts_state(&unbound_ann.announcement, Some(&facts));
        prop_assert!(!unbound.is_verified());
        prop_assert_eq!(unbound.disclosure(), FACTS_MISMATCH_DISCLOSURE);
    }

    #[test]
    fn arbitrate_picks_highest_seq_and_breaks_ties_by_layer_order(
        world_seed in any::<[u8; 32]>(),
        reg_key in any::<[u8; 32]>(),
        invite_seq in 1u64..500u64,
        pkarr_seq in 1u64..500u64,
        reg_seq in 1u64..500u64,
    ) {
        let wkey = SigningKey::from_bytes(&world_seed);
        let wid = wkey.verifying_key().to_bytes();

        let a_invite = make_announcement(&wkey, "W", invite_seq, Occupancy::HasRoom, Visibility::Listed, NOW + 3_600, None);
        let a_pkarr = make_announcement(&wkey, "W", pkarr_seq, Occupancy::HasRoom, Visibility::Listed, NOW + 3_600, None);
        let a_reg = make_announcement(&wkey, "W", reg_seq, Occupancy::HasRoom, Visibility::Listed, NOW + 3_600, None);

        // Pass offers in scrambled order; arbitrate must sort by Layer order.
        let offers = vec![
            (Layer::Registry(reg_key), Offer::Announcement(a_reg)),
            (Layer::Pkarr, Offer::Announcement(a_pkarr)),
            (Layer::Invite, Offer::Announcement(a_invite)),
        ];
        let res = arbitrate(&wid, offers, NOW).expect("at least one valid offer");
        let max_seq = invite_seq.max(pkarr_seq).max(reg_seq);
        prop_assert_eq!(res.announcement.announcement.seq, max_seq);

        let expected_layer = if invite_seq == max_seq {
            Layer::Invite
        } else if pkarr_seq == max_seq {
            Layer::Pkarr
        } else {
            Layer::Registry(reg_key)
        };
        prop_assert_eq!(res.layer, expected_layer);
        prop_assert_eq!(res.considered.len(), 3);
        prop_assert_eq!(res.considered[0].0, Layer::Invite);
        prop_assert_eq!(res.considered[1].0, Layer::Pkarr);
        prop_assert_eq!(res.considered[2].0, Layer::Registry(reg_key));
        let chosen_count = res
            .considered
            .iter()
            .filter(|(_, outcome)| matches!(outcome, Outcome::Chosen))
            .count();
        prop_assert_eq!(chosen_count, 1);
    }

    #[test]
    fn search_and_registry_offer_dedup_highest_seq_and_filter_occupancy(
        reg1_seed in any::<[u8; 32]>(),
        reg2_seed in any::<[u8; 32]>(),
        world_seed in any::<[u8; 32]>(),
        low_seq in 1u64..100u64,
        delta in 1u64..50u64,
    ) {
        let high_seq = low_seq + delta;
        let wkey = SigningKey::from_bytes(&world_seed);
        let wid = wkey.verifying_key().to_bytes();

        let a_low = make_announcement(&wkey, "Harbor Bay", low_seq, Occupancy::HasRoom, Visibility::Listed, NOW + 3_600, None);
        let a_high = make_announcement(&wkey, "Harbor Bay", high_seq, Occupancy::NearFull, Visibility::Listed, NOW + 3_600, None);

        let mut r1 = Registry::new(SigningKey::from_bytes(&reg1_seed), "r1").unwrap();
        r1.include(a_low, NOW - 20).unwrap();
        let l1 = r1.publish(NOW - 10).unwrap();

        let mut r2 = Registry::new(SigningKey::from_bytes(&reg2_seed), "r2").unwrap();
        r2.include(a_high, NOW - 20).unwrap();
        let l2 = r2.publish(NOW - 10).unwrap();

        prop_assert!(matches!(registry_offer(&l1, &wid), Offer::Announcement(_)));
        prop_assert!(matches!(registry_offer(&l2, &wid), Offer::Announcement(_)));

        let lists = [l1, l2];
        let all = search(&lists, "harbor", NOW);
        prop_assert_eq!(all.len(), 1);
        prop_assert_eq!(all[0].announcement.announcement.seq, high_seq);

        let near_full = search_filtered(&lists, "harbor", Some(Occupancy::NearFull), NOW);
        prop_assert_eq!(near_full.len(), 1);
        let full = search_filtered(&lists, "harbor", Some(Occupancy::Full), NOW);
        prop_assert!(full.is_empty());
    }
}
