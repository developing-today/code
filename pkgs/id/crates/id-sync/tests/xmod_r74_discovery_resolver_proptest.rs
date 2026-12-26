//! Property-based audit suite for `id_sync::discovery_resolver` (Run 74, Refs #4406).

#![allow(clippy::unwrap_used, clippy::expect_used)]

use ed25519_dalek::SigningKey;
use id_sync::announcement::{Announcement, Occupancy, SignedAnnouncement, Subject, Visibility};
use id_sync::discovery_resolver::{
    Layer, Offer, Outcome, arbitrate, registry_offer, search, search_filtered,
};
use id_sync::registry::{Registry, SignedRegistryList};
use proptest::prelude::*;

const NOW: u64 = 1_763_500_000;

fn make_signed(
    world_seed: [u8; 32],
    name: &str,
    description: &str,
    occupancy: Occupancy,
    tags: Vec<String>,
    visibility: Visibility,
    seq: u64,
) -> SignedAnnouncement {
    let key = SigningKey::from_bytes(&world_seed);
    SignedAnnouncement::sign(
        &key,
        Announcement {
            world_id: key.verifying_key().to_bytes(),
            name: name.to_owned(),
            description: description.to_owned(),
            subject: Subject::Endpoint {
                node_id: [8; 32],
                relay: None,
            },
            occupancy,
            tags,
            visibility,
            issued_at: NOW - 60,
            expires_at: NOW + 3_600,
            seq,
            facts_hash: None,
        },
    )
    .unwrap()
}

fn make_registry(reg_byte: u8, entries: Vec<SignedAnnouncement>) -> SignedRegistryList {
    let mut reg = Registry::new(SigningKey::from_bytes(&[reg_byte; 32]), "curated").unwrap();
    for ann in entries {
        reg.include(ann, NOW - 30).unwrap();
    }
    reg.publish(NOW - 10).unwrap()
}

fn occupancy_strategy() -> impl Strategy<Value = Occupancy> {
    prop_oneof![
        Just(Occupancy::HasRoom),
        Just(Occupancy::NearFull),
        Just(Occupancy::Full),
    ]
}

proptest! {
    /// `arbitrate` always selects the highest valid `seq` regardless of input offer order,
    /// breaks equal-`seq` ties in strict §6 `Layer` order (`Invite < Pkarr < Registry`),
    /// and marks every other valid offer `Superseded`.
    #[test]
    fn arbitrate_picks_highest_seq_and_breaks_ties_by_layer_order(
        world_seed in any::<[u8; 32]>(),
        seq_invite in 1_u64..=100_u64,
        seq_pkarr in 1_u64..=100_u64,
        seq_reg in 1_u64..=100_u64,
        reg_key in any::<[u8; 32]>(),
    ) {
        let world_id = SigningKey::from_bytes(&world_seed).verifying_key().to_bytes();
        let a_inv = make_signed(world_seed, "Harbor", "desc", Occupancy::HasRoom, vec![], Visibility::Listed, seq_invite);
        let a_pk = make_signed(world_seed, "Harbor", "desc", Occupancy::HasRoom, vec![], Visibility::Listed, seq_pkarr);
        let a_reg = make_signed(world_seed, "Harbor", "desc", Occupancy::HasRoom, vec![], Visibility::Listed, seq_reg);

        // Pass offers in reversed layer order to verify sorting independence.
        let offers = vec![
            (Layer::Registry(reg_key), Offer::Announcement(a_reg)),
            (Layer::Pkarr, Offer::Announcement(a_pk)),
            (Layer::Invite, Offer::Announcement(a_inv)),
        ];
        let res = arbitrate(&world_id, offers, NOW).unwrap();

        let max_seq = seq_invite.max(seq_pkarr).max(seq_reg);
        let expected_layer = if seq_invite == max_seq {
            Layer::Invite
        } else if seq_pkarr == max_seq {
            Layer::Pkarr
        } else {
            Layer::Registry(reg_key)
        };

        prop_assert_eq!(res.announcement.announcement.seq, max_seq);
        prop_assert_eq!(res.layer, expected_layer);
        prop_assert_eq!(res.considered.len(), 3);
        prop_assert_eq!(res.considered[0].0, Layer::Invite);
        prop_assert_eq!(res.considered[1].0, Layer::Pkarr);
        prop_assert_eq!(res.considered[2].0, Layer::Registry(reg_key));

        let chosen_count = res
            .considered
            .iter()
            .filter(|(_, o)| *o == Outcome::Chosen)
            .count();
        prop_assert_eq!(chosen_count, 1);
    }

    /// `arbitrate` refuses unlisted announcements from a `Layer::Registry`, foreign
    /// `world_id`s, tampered signatures, and expired announcements without blocking
    /// a valid offer from another layer.
    #[test]
    fn arbitrate_refuses_rogue_registry_foreign_and_forged_offers(
        world_seed in any::<[u8; 32]>(),
        other_seed in any::<[u8; 32]>(),
        valid_seq in 1_u64..=50_u64,
    ) {
        prop_assume!(world_seed != other_seed);
        let world_id = SigningKey::from_bytes(&world_seed).verifying_key().to_bytes();

        let valid = make_signed(world_seed, "Harbor", "desc", Occupancy::HasRoom, vec![], Visibility::Unlisted, valid_seq);
        let rogue_unlisted = make_signed(world_seed, "Harbor", "desc", Occupancy::HasRoom, vec![], Visibility::Unlisted, valid_seq + 100);
        let foreign = make_signed(other_seed, "Other", "desc", Occupancy::HasRoom, vec![], Visibility::Listed, valid_seq + 200);
        let mut forged = make_signed(world_seed, "Harbor", "desc", Occupancy::HasRoom, vec![], Visibility::Listed, valid_seq + 300);
        forged.announcement.seq += 1;

        let res = arbitrate(
            &world_id,
            vec![
                (Layer::Invite, Offer::Announcement(valid.clone())),
                (Layer::Pkarr, Offer::Announcement(forged)),
                (Layer::Registry([1; 32]), Offer::Announcement(rogue_unlisted)),
                (Layer::Registry([2; 32]), Offer::Announcement(foreign)),
            ],
            NOW,
        )
        .unwrap();

        prop_assert_eq!(res.layer, Layer::Invite);
        prop_assert_eq!(res.announcement.clone(), valid);
        prop_assert!(matches!(res.considered[1].1, Outcome::Refused(_)));
        prop_assert!(matches!(res.considered[2].1, Outcome::Refused(_)));
        prop_assert!(matches!(res.considered[3].1, Outcome::Refused(_)));

        // Expired at NOW + 3_600 fails closed across all layers.
        prop_assert!(
            arbitrate(
                &world_id,
                vec![(Layer::Invite, Offer::Announcement(res.announcement))],
                NOW + 3_600,
            )
            .is_err()
        );
    }

    /// `registry_offer` returns `Offer::Announcement`, `Offer::Delisted`, or `Offer::Absent`
    /// accurately, and `search` / `search_filtered` deduplicate by highest `seq`, sort by
    /// `(name, world_id)`, and apply occupancy filtering conjunctively.
    #[test]
    fn registry_offer_and_search_filtered_deduplicate_and_filter_accurately(
        world_a_seed in any::<[u8; 32]>(),
        world_b_seed in any::<[u8; 32]>(),
        occ_a in occupancy_strategy(),
        occ_b in occupancy_strategy(),
        seq_old in 1_u64..=50_u64,
        seq_delta in 1_u64..=50_u64,
    ) {
        prop_assume!(world_a_seed != world_b_seed);
        let id_a = SigningKey::from_bytes(&world_a_seed).verifying_key().to_bytes();
        let id_b = SigningKey::from_bytes(&world_b_seed).verifying_key().to_bytes();
        let seq_new = seq_old + seq_delta;

        let a_old = make_signed(world_a_seed, "alpha", "quiet cove", occ_a, vec!["calm".to_owned()], Visibility::Listed, seq_old);
        let a_new = make_signed(world_a_seed, "alpha", "quiet cove", occ_a, vec!["calm".to_owned()], Visibility::Listed, seq_new);
        let b_ann = make_signed(world_b_seed, "beta", "busy town", occ_b, vec!["lively".to_owned()], Visibility::Listed, 1);

        let reg1 = make_registry(1, vec![a_old, b_ann.clone()]);
        let reg2 = make_registry(2, vec![a_new.clone()]);

        // Delisted world produces Offer::Delisted.
        let mut reg3_builder = Registry::new(SigningKey::from_bytes(&[3; 32]), "curated").unwrap();
        reg3_builder.include(b_ann, NOW - 30).unwrap();
        reg3_builder.delist(id_b, "archived", NOW - 20).unwrap();
        let reg3 = reg3_builder.publish(NOW - 10).unwrap();

        prop_assert_eq!(registry_offer(&reg2, &id_a), Offer::Announcement(a_new));
        prop_assert_eq!(registry_offer(&reg3, &id_b), Offer::Delisted("archived".to_owned()));
        prop_assert_eq!(registry_offer(&reg2, &id_b), Offer::Absent);

        let lists = vec![reg1, reg2, reg3];
        let all = search(&lists, "", NOW);
        prop_assert_eq!(all.len(), 2);
        prop_assert_eq!(all[0].announcement.announcement.name.as_str(), "alpha");
        prop_assert_eq!(all[0].announcement.announcement.seq, seq_new);
        prop_assert_eq!(all[1].announcement.announcement.name.as_str(), "beta");

        // Occupancy filter matches exact occupancy.
        let only_a_occ = search_filtered(&lists, "", Some(occ_a), NOW);
        let expected_len = if occ_a == occ_b { 2 } else { 1 };
        prop_assert_eq!(only_a_occ.len(), expected_len);
        prop_assert!(only_a_occ.iter().all(|e| e.announcement.announcement.occupancy == occ_a));
    }
}
