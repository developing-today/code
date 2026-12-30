#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! Property-based audit suite for `id_sync::discovery_resolver`.
//!
//! Covers `arbitrate` highest-seq selection and §6 tie-breaking order,
//! refusal of unlisted registry entries / wrong-world / expired offers,
//! tombstone isolation across layers, `registry_offer` lookup semantics,
//! and `search` / `search_filtered` deduplication, ordering, case folding,
//! and coarse occupancy filtering.

use ed25519_dalek::SigningKey;
use id_sync::announcement::{Announcement, Occupancy, SignedAnnouncement, Subject, Visibility};
use id_sync::discovery_resolver::{
    Layer, Offer, Outcome, arbitrate, registry_offer, search, search_filtered,
};
use id_sync::registry::Registry;
use proptest::prelude::*;

const NOW: u64 = 1_763_500_000;

fn make_announcement(
    key: &SigningKey,
    name: &str,
    description: &str,
    tags: Vec<String>,
    occupancy: Occupancy,
    visibility: Visibility,
    seq: u64,
    expires_at: u64,
) -> SignedAnnouncement {
    SignedAnnouncement::sign(
        key,
        Announcement {
            world_id: key.verifying_key().to_bytes(),
            name: name.to_owned(),
            description: description.to_owned(),
            subject: Subject::Endpoint {
                node_id: [9u8; 32],
                relay: None,
            },
            occupancy,
            tags,
            visibility,
            issued_at: NOW - 60,
            expires_at,
            seq,
            facts_hash: None,
        },
    )
    .unwrap()
}

fn arb_occupancy() -> impl Strategy<Value = Occupancy> {
    prop_oneof![
        Just(Occupancy::HasRoom),
        Just(Occupancy::NearFull),
        Just(Occupancy::Full),
    ]
}

proptest! {
    #[test]
    fn arbitrate_picks_highest_seq_and_breaks_ties_by_layer_order(
        world_seed in any::<[u8; 32]>(),
        reg_key in any::<[u8; 32]>(),
        seq_invite in 1u64..10_000,
        seq_pkarr in 1u64..10_000,
        seq_reg in 1u64..10_000,
    ) {
        let key = SigningKey::from_bytes(&world_seed);
        let world_id = key.verifying_key().to_bytes();

        let a_invite = make_announcement(
            &key, "World", "desc", vec![], Occupancy::HasRoom, Visibility::Listed, seq_invite, NOW + 600,
        );
        let a_pkarr = make_announcement(
            &key, "World", "desc", vec![], Occupancy::HasRoom, Visibility::Listed, seq_pkarr, NOW + 600,
        );
        let a_reg = make_announcement(
            &key, "World", "desc", vec![], Occupancy::HasRoom, Visibility::Listed, seq_reg, NOW + 600,
        );

        // Pass offers in reverse order to verify arbitrate sorts by Layer order.
        let offers = vec![
            (Layer::Registry(reg_key), Offer::Announcement(a_reg)),
            (Layer::Pkarr, Offer::Announcement(a_pkarr)),
            (Layer::Invite, Offer::Announcement(a_invite)),
        ];

        let res = arbitrate(&world_id, offers, NOW).unwrap();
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
        prop_assert_eq!(res.considered[0].0, Layer::Invite);
        prop_assert_eq!(res.considered[1].0, Layer::Pkarr);
        prop_assert_eq!(res.considered[2].0, Layer::Registry(reg_key));

        let chosen_count = res
            .considered
            .iter()
            .filter(|(_, o)| matches!(o, Outcome::Chosen))
            .count();
        prop_assert_eq!(chosen_count, 1);
    }

    #[test]
    fn arbitrate_rejects_unlisted_from_registry_wrong_world_and_expired_without_tombstone_leak(
        world_seed in any::<[u8; 32]>(),
        other_seed in any::<[u8; 32]>(),
        reg_a in any::<[u8; 32]>(),
        reg_b in any::<[u8; 32]>(),
        seq_valid in 1u64..5_000,
        seq_unlisted in 5_001u64..10_000,
    ) {
        prop_assume!(world_seed != other_seed);
        prop_assume!(reg_a != reg_b);

        let key = SigningKey::from_bytes(&world_seed);
        let other_key = SigningKey::from_bytes(&other_seed);
        let world_id = key.verifying_key().to_bytes();

        let valid_invite = make_announcement(
            &key, "Alpha", "live", vec![], Occupancy::HasRoom, Visibility::Unlisted, seq_valid, NOW + 600,
        );
        // Higher seq from a registry, but unlisted -> must be refused by registry check.
        let unlisted_reg = make_announcement(
            &key, "Alpha", "unlisted", vec![], Occupancy::HasRoom, Visibility::Unlisted, seq_unlisted, NOW + 600,
        );
        // Wrong world on pkarr -> must be refused.
        let wrong_world = make_announcement(
            &other_key, "Other", "wrong", vec![], Occupancy::HasRoom, Visibility::Listed, seq_unlisted, NOW + 600,
        );

        let offers = vec![
            (Layer::Invite, Offer::Announcement(valid_invite)),
            (Layer::Pkarr, Offer::Announcement(wrong_world)),
            (Layer::Registry(reg_a), Offer::Announcement(unlisted_reg)),
            (Layer::Registry(reg_b), Offer::Delisted("spam".to_owned())),
        ];
        let res = arbitrate(&world_id, offers, NOW).unwrap();
        prop_assert_eq!(res.layer, Layer::Invite);
        prop_assert_eq!(res.announcement.announcement.seq, seq_valid);

        // Expired announcement with no other valid offers must fail arbitrate.
        let expired = make_announcement(
            &key, "Alpha", "old", vec![], Occupancy::HasRoom, Visibility::Listed, seq_valid, NOW - 1,
        );
        let err = arbitrate(
            &world_id,
            vec![
                (Layer::Invite, Offer::Announcement(expired)),
                (Layer::Pkarr, Offer::Absent),
                (Layer::Registry(reg_a), Offer::Failed("timeout".to_owned())),
            ],
            NOW,
        );
        prop_assert!(err.is_err());

        // Empty offers also fails cleanly.
        prop_assert!(arbitrate(&world_id, Vec::new(), NOW).is_err());
    }

    #[test]
    fn search_and_registry_offer_deduplicate_by_highest_seq_and_filter_occupancy(
        seed_a in any::<[u8; 32]>(),
        seed_b in any::<[u8; 32]>(),
        reg_seed_1 in any::<[u8; 32]>(),
        reg_seed_2 in any::<[u8; 32]>(),
        seq_low in 1u64..1_000,
        seq_delta in 1u64..1_000,
        occ_a in arb_occupancy(),
        occ_b in arb_occupancy(),
    ) {
        prop_assume!(seed_a != seed_b);
        prop_assume!(reg_seed_1 != reg_seed_2);

        let key_a = SigningKey::from_bytes(&seed_a);
        let key_b = SigningKey::from_bytes(&seed_b);
        let seq_high = seq_low + seq_delta;

        let a_low = make_announcement(
            &key_a, "HarborOne", "Calm Bay", vec!["Sailing".to_owned()], occ_a, Visibility::Listed, seq_low, NOW + 3600,
        );
        let a_high = make_announcement(
            &key_a, "HarborOne", "Calm Bay", vec!["Sailing".to_owned()], occ_a, Visibility::Listed, seq_high, NOW + 3600,
        );
        let b_entry = make_announcement(
            &key_b, "AnchorTwo", "Quiet Cove", vec!["Fishing".to_owned()], occ_b, Visibility::Listed, seq_low, NOW + 3600,
        );

        let mut r1 = Registry::new(SigningKey::from_bytes(&reg_seed_1), "reg-1").unwrap();
        r1.include(a_low, NOW - 30).unwrap();
        r1.include(b_entry, NOW - 30).unwrap();
        let list1 = r1.publish(NOW - 10).unwrap();

        let mut r2 = Registry::new(SigningKey::from_bytes(&reg_seed_2), "reg-2").unwrap();
        r2.include(a_high, NOW - 30).unwrap();
        let list2 = r2.publish(NOW - 10).unwrap();

        // registry_offer finds included world and returns Absent for unknown world.
        prop_assert!(matches!(
            registry_offer(&list2, &key_a.verifying_key().to_bytes()),
            Offer::Announcement(_)
        ));
        prop_assert_eq!(
            registry_offer(&list2, &key_b.verifying_key().to_bytes()),
            Offer::Absent
        );

        let lists = vec![list1, list2];
        let all = search(&lists, "", NOW);
        prop_assert_eq!(all.len(), 2);
        // Sorted by name: AnchorTwo before HarborOne.
        prop_assert_eq!(all[0].announcement.announcement.name.as_str(), "AnchorTwo");
        prop_assert_eq!(all[1].announcement.announcement.name.as_str(), "HarborOne");
        // HarborOne deduplicated to highest seq.
        prop_assert_eq!(all[1].announcement.announcement.seq, seq_high);

        // Case-insensitive tag match.
        let by_tag = search(&lists, "  SAILING  ", NOW);
        prop_assert_eq!(by_tag.len(), 1);
        prop_assert_eq!(by_tag[0].announcement.announcement.world_id, key_a.verifying_key().to_bytes());

        // Coarse occupancy filter matches exact occupancy only.
        let filtered = search_filtered(&lists, "", Some(occ_a), NOW);
        for row in &filtered {
            prop_assert_eq!(row.announcement.announcement.occupancy, occ_a);
        }
        let expected_count = usize::from(true) + usize::from(occ_b == occ_a);
        prop_assert_eq!(filtered.len(), expected_count);
    }
}
