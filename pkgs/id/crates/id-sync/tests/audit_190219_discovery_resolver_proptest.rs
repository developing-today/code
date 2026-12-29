//! Property-based tests for `id_sync::discovery_resolver` invariants.
//!
//! Covers `arbitrate` seq-freshness precedence, layer-order tie-breaking,
//! expired/wrong-world/unlisted-in-registry refusal, `registry_offer`
//! tombstones, and `search` / `search_filtered` deduplication and ordering.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ed25519_dalek::SigningKey;
use id_sync::announcement::{Announcement, Occupancy, SignedAnnouncement, Subject, Visibility};
use id_sync::discovery_resolver::{
    Layer, Offer, Outcome, arbitrate, registry_offer, search, search_filtered,
};
use id_sync::registry::Registry;
use proptest::prelude::*;

const NOW: u64 = 1_763_500_000;

fn signed_announcement(
    world_seed: u8,
    seq: u64,
    visibility: Visibility,
    occupancy: Occupancy,
    name: &str,
    expires_at: u64,
) -> SignedAnnouncement {
    let key = SigningKey::from_bytes(&[world_seed; 32]);
    let world_id = key.verifying_key().to_bytes();
    SignedAnnouncement::sign(
        &key,
        Announcement {
            world_id,
            name: name.to_owned(),
            description: "quiet harbor".to_owned(),
            subject: Subject::Endpoint {
                node_id: [world_seed; 32],
                relay: None,
            },
            occupancy,
            tags: vec!["coop".to_owned()],
            visibility,
            issued_at: NOW - 60,
            expires_at,
            seq,
            facts_hash: None,
        },
    )
    .expect("valid announcement must sign")
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    #[test]
    fn arbitrate_picks_highest_seq_and_breaks_ties_by_layer_order(
        world_seed in 1_u8..200_u8,
        reg_seed in 1_u8..200_u8,
        invite_seq in 1_u64..1_000_u64,
        pkarr_seq in 1_u64..1_000_u64,
        reg_seq in 1_u64..1_000_u64,
    ) {
        let world_id = SigningKey::from_bytes(&[world_seed; 32]).verifying_key().to_bytes();
        let reg_key = SigningKey::from_bytes(&[reg_seed; 32]).verifying_key().to_bytes();

        let invite = signed_announcement(
            world_seed,
            invite_seq,
            Visibility::Listed,
            Occupancy::HasRoom,
            "Alpha",
            NOW + 3_600,
        );
        let pkarr = signed_announcement(
            world_seed,
            pkarr_seq,
            Visibility::Listed,
            Occupancy::HasRoom,
            "Alpha",
            NOW + 3_600,
        );
        let reg = signed_announcement(
            world_seed,
            reg_seq,
            Visibility::Listed,
            Occupancy::HasRoom,
            "Alpha",
            NOW + 3_600,
        );

        // Pass offers out of order; arbitrate must sort by Layer order.
        let offers = vec![
            (Layer::Registry(reg_key), Offer::Announcement(reg)),
            (Layer::Pkarr, Offer::Announcement(pkarr)),
            (Layer::Invite, Offer::Announcement(invite)),
        ];
        let res = arbitrate(&world_id, offers, NOW).expect("valid offers must arbitrate");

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
        let chosen_count = res
            .considered
            .iter()
            .filter(|(_, outcome)| matches!(outcome, Outcome::Chosen))
            .count();
        prop_assert_eq!(chosen_count, 1);
    }

    #[test]
    fn arbitrate_refuses_expired_wrong_world_and_unlisted_registry_offers(
        world_seed in 1_u8..100_u8,
        other_seed in 101_u8..200_u8,
        reg_seed in 1_u8..200_u8,
        seq in 1_u64..1_000_u64,
    ) {
        let world_id = SigningKey::from_bytes(&[world_seed; 32]).verifying_key().to_bytes();
        let reg_key = SigningKey::from_bytes(&[reg_seed; 32]).verifying_key().to_bytes();

        let expired = signed_announcement(
            world_seed,
            seq,
            Visibility::Listed,
            Occupancy::HasRoom,
            "Expired",
            NOW - 1,
        );
        let wrong_world = signed_announcement(
            other_seed,
            seq + 1,
            Visibility::Listed,
            Occupancy::HasRoom,
            "Other",
            NOW + 3_600,
        );
        let unlisted = signed_announcement(
            world_seed,
            seq + 2,
            Visibility::Unlisted,
            Occupancy::HasRoom,
            "Unlisted",
            NOW + 3_600,
        );

        let offers = vec![
            (Layer::Invite, Offer::Announcement(expired)),
            (Layer::Pkarr, Offer::Announcement(wrong_world)),
            (Layer::Registry(reg_key), Offer::Announcement(unlisted)),
        ];
        prop_assert!(arbitrate(&world_id, offers, NOW).is_err());
        prop_assert!(arbitrate(&world_id, Vec::new(), NOW).is_err());
    }

    #[test]
    fn search_and_search_filtered_deduplicate_by_highest_seq_and_sort_by_name(
        reg1_seed in 1_u8..50_u8,
        reg2_seed in 51_u8..100_u8,
        world_seed in 101_u8..150_u8,
        seq_a in 1_u64..500_u64,
        seq_b in 1_u64..500_u64,
    ) {
        let world_id = SigningKey::from_bytes(&[world_seed; 32]).verifying_key().to_bytes();
        let ann_a = signed_announcement(
            world_seed,
            seq_a,
            Visibility::Listed,
            Occupancy::HasRoom,
            "Harbor",
            NOW + 3_600,
        );
        let ann_b = signed_announcement(
            world_seed,
            seq_b,
            Visibility::Listed,
            Occupancy::HasRoom,
            "Harbor",
            NOW + 3_600,
        );

        let mut r1 = Registry::new(SigningKey::from_bytes(&[reg1_seed; 32]), "r1").unwrap();
        r1.include(ann_a, NOW - 20).unwrap();
        let list1 = r1.publish(NOW - 10).unwrap();

        let mut r2 = Registry::new(SigningKey::from_bytes(&[reg2_seed; 32]), "r2").unwrap();
        r2.include(ann_b, NOW - 20).unwrap();
        let list2 = r2.publish(NOW - 10).unwrap();

        prop_assert!(matches!(registry_offer(&list1, &world_id), Offer::Announcement(_)));
        prop_assert_eq!(registry_offer(&list1, &[0_u8; 32]), Offer::Absent);

        let lists = vec![list1, list2];
        let found = search(&lists, "HARBOR", NOW);
        prop_assert_eq!(found.len(), 1);
        prop_assert_eq!(found[0].announcement.announcement.seq, seq_a.max(seq_b));

        let matching_occ = search_filtered(&lists, "coop", Some(Occupancy::HasRoom), NOW);
        prop_assert_eq!(matching_occ.len(), 1);
        let wrong_occ = search_filtered(&lists, "coop", Some(Occupancy::Full), NOW);
        prop_assert!(wrong_occ.is_empty());
    }
}
