//! Property-based tests for `id_sync::discovery_resolver` (Run 190, seed `f5be0d4c1aff97bd`).
//!
//! Refs #10708, Refs #15646.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ed25519_dalek::SigningKey;
use id_sync::announcement::{Announcement, Occupancy, SignedAnnouncement, Subject, Visibility};
use id_sync::discovery_resolver::{
    Layer, Offer, Outcome, arbitrate, registry_offer, search, search_filtered,
};
use id_sync::registry::{Registry, SignedRegistryList};
use proptest::prelude::*;

const NOW: u64 = 1_763_500_000;

fn signed_announcement(
    seed: [u8; 32],
    name: &str,
    description: &str,
    tags: Vec<String>,
    occupancy: Occupancy,
    visibility: Visibility,
    seq: u64,
    expires_at: u64,
) -> SignedAnnouncement {
    let key = SigningKey::from_bytes(&seed);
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
            expires_at,
            seq,
            facts_hash: None,
        },
    )
    .unwrap()
}

fn registry_list(reg_seed: [u8; 32], announcements: Vec<SignedAnnouncement>) -> SignedRegistryList {
    let key = SigningKey::from_bytes(&reg_seed);
    let mut reg = Registry::new(key, "proptest registry").unwrap();
    for ann in announcements {
        reg.include(ann, NOW - 30).unwrap();
    }
    reg.publish(NOW - 10).unwrap()
}

fn arb_occupancy() -> impl Strategy<Value = Occupancy> {
    prop_oneof![
        Just(Occupancy::HasRoom),
        Just(Occupancy::NearFull),
        Just(Occupancy::Full),
    ]
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    #[test]
    fn prop_arbitrate_picks_highest_seq_regardless_of_layer_and_input_order(
        world_seed in any::<[u8; 32]>(),
        reg_key in any::<[u8; 32]>(),
        s_inv in 1u64..=1_000,
        s_pkarr in 1u64..=1_000,
        s_reg in 1u64..=1_000,
        reverse_input in any::<bool>(),
    ) {
        prop_assume!(s_inv != s_pkarr && s_inv != s_reg && s_pkarr != s_reg);
        let a_inv = signed_announcement(world_seed, "W", "d", vec![], Occupancy::HasRoom, Visibility::Listed, s_inv, NOW + 3_600);
        let a_pkarr = signed_announcement(world_seed, "W", "d", vec![], Occupancy::HasRoom, Visibility::Listed, s_pkarr, NOW + 3_600);
        let a_reg = signed_announcement(world_seed, "W", "d", vec![], Occupancy::HasRoom, Visibility::Listed, s_reg, NOW + 3_600);
        let wid = a_inv.announcement.world_id;

        let mut offers = vec![
            (Layer::Invite, Offer::Announcement(a_inv)),
            (Layer::Pkarr, Offer::Announcement(a_pkarr)),
            (Layer::Registry(reg_key), Offer::Announcement(a_reg)),
        ];
        if reverse_input {
            offers.reverse();
        }

        let res = arbitrate(&wid, offers, NOW).unwrap();
        let max_seq = s_inv.max(s_pkarr).max(s_reg);
        prop_assert_eq!(res.announcement.announcement.seq, max_seq);

        let expected_layer = if max_seq == s_inv {
            Layer::Invite
        } else if max_seq == s_pkarr {
            Layer::Pkarr
        } else {
            Layer::Registry(reg_key)
        };
        prop_assert_eq!(res.layer, expected_layer);
        prop_assert_eq!(res.considered.len(), 3);
        prop_assert!(res.considered.windows(2).all(|w| w[0].0 <= w[1].0));
        let chosen_count = res.considered.iter().filter(|(_, o)| *o == Outcome::Chosen).count();
        prop_assert_eq!(chosen_count, 1);
    }

    #[test]
    fn prop_arbitrate_tiebreaks_equal_seq_in_section6_layer_order(
        world_seed in any::<[u8; 32]>(),
        reg_a in any::<[u8; 32]>(),
        reg_b in any::<[u8; 32]>(),
        seq in 1u64..=10_000,
    ) {
        prop_assume!(reg_a != reg_b);
        let (lo_reg, hi_reg) = if reg_a < reg_b { (reg_a, reg_b) } else { (reg_b, reg_a) };
        let ann = signed_announcement(world_seed, "Tie", "desc", vec![], Occupancy::HasRoom, Visibility::Listed, seq, NOW + 3_600);
        let wid = ann.announcement.world_id;

        // Invite beats Pkarr and Registry on equal seq.
        let r1 = arbitrate(
            &wid,
            vec![
                (Layer::Registry(lo_reg), Offer::Announcement(ann.clone())),
                (Layer::Pkarr, Offer::Announcement(ann.clone())),
                (Layer::Invite, Offer::Announcement(ann.clone())),
            ],
            NOW,
        )
        .unwrap();
        prop_assert_eq!(r1.layer, Layer::Invite);

        // Pkarr beats Registry on equal seq.
        let r2 = arbitrate(
            &wid,
            vec![
                (Layer::Registry(lo_reg), Offer::Announcement(ann.clone())),
                (Layer::Pkarr, Offer::Announcement(ann.clone())),
            ],
            NOW,
        )
        .unwrap();
        prop_assert_eq!(r2.layer, Layer::Pkarr);

        // Lower registry key wins tie between two registries.
        let r3 = arbitrate(
            &wid,
            vec![
                (Layer::Registry(hi_reg), Offer::Announcement(ann.clone())),
                (Layer::Registry(lo_reg), Offer::Announcement(ann)),
            ],
            NOW,
        )
        .unwrap();
        prop_assert_eq!(r3.layer, Layer::Registry(lo_reg));
    }

    #[test]
    fn prop_arbitrate_rejects_unlisted_from_registry_but_accepts_from_invite_or_pkarr(
        world_seed in any::<[u8; 32]>(),
        reg_key in any::<[u8; 32]>(),
        seq in 1u64..=10_000,
        use_invite in any::<bool>(),
    ) {
        let unlisted = signed_announcement(world_seed, "Private", "secret", vec![], Occupancy::HasRoom, Visibility::Unlisted, seq, NOW + 3_600);
        let wid = unlisted.announcement.world_id;

        // Registry alone offering an Unlisted world must fail.
        let reg_only = arbitrate(
            &wid,
            vec![(Layer::Registry(reg_key), Offer::Announcement(unlisted.clone()))],
            NOW,
        );
        prop_assert!(reg_only.is_err());

        // Invite or Pkarr offering the same Unlisted world succeeds even if Registry also offers higher seq.
        let higher_unlisted = signed_announcement(world_seed, "Private", "secret", vec![], Occupancy::HasRoom, Visibility::Unlisted, seq + 10, NOW + 3_600);
        let direct_layer = if use_invite { Layer::Invite } else { Layer::Pkarr };
        let res = arbitrate(
            &wid,
            vec![
                (Layer::Registry(reg_key), Offer::Announcement(higher_unlisted)),
                (direct_layer, Offer::Announcement(unlisted)),
            ],
            NOW,
        )
        .unwrap();
        prop_assert_eq!(res.layer, direct_layer);
        prop_assert_eq!(res.announcement.announcement.seq, seq);
        let reg_outcome = res.considered.iter().find(|(l, _)| *l == Layer::Registry(reg_key)).unwrap();
        prop_assert!(matches!(reg_outcome.1, Outcome::Refused(_)));
    }

    #[test]
    fn prop_arbitrate_rejects_wrong_world_id_and_expired_announcements(
        world_seed in any::<[u8; 32]>(),
        other_seed in any::<[u8; 32]>(),
        seq in 1u64..=1_000,
    ) {
        prop_assume!(world_seed != other_seed);
        let key = SigningKey::from_bytes(&world_seed);
        let wid = key.verifying_key().to_bytes();

        let wrong_world = signed_announcement(other_seed, "Other", "d", vec![], Occupancy::HasRoom, Visibility::Listed, seq, NOW + 3_600);
        let expired = signed_announcement(world_seed, "Old", "d", vec![], Occupancy::HasRoom, Visibility::Listed, seq, NOW);

        prop_assert!(arbitrate(&wid, vec![], NOW).is_err());
        prop_assert!(arbitrate(&wid, vec![(Layer::Invite, Offer::Announcement(wrong_world))], NOW).is_err());
        prop_assert!(arbitrate(&wid, vec![(Layer::Pkarr, Offer::Announcement(expired))], NOW).is_err());
    }

    #[test]
    fn prop_arbitrate_delisted_or_failed_registry_never_voids_other_layers(
        world_seed in any::<[u8; 32]>(),
        reg_a in any::<[u8; 32]>(),
        reg_b in any::<[u8; 32]>(),
        seq in 1u64..=1_000,
        reason in "[a-z ]{1,24}",
    ) {
        prop_assume!(reg_a != reg_b);
        let ann = signed_announcement(world_seed, "Alive", "d", vec![], Occupancy::HasRoom, Visibility::Listed, seq, NOW + 3_600);
        let wid = ann.announcement.world_id;

        let res = arbitrate(
            &wid,
            vec![
                (Layer::Registry(reg_a), Offer::Delisted(reason.clone())),
                (Layer::Registry(reg_b), Offer::Failed(reason.clone())),
                (Layer::Pkarr, Offer::Announcement(ann)),
            ],
            NOW,
        )
        .unwrap();
        prop_assert_eq!(res.layer, Layer::Pkarr);
        prop_assert!(res.considered.contains(&(Layer::Registry(reg_a), Outcome::Delisted(reason.clone()))));
        prop_assert!(res.considered.contains(&(Layer::Registry(reg_b), Outcome::Failed(reason))));
    }

    #[test]
    fn prop_search_merges_duplicate_worlds_by_highest_seq_and_sorts_by_name(
        seed_a in any::<[u8; 32]>(),
        seed_b in any::<[u8; 32]>(),
        seq_lo in 1u64..=500,
        seq_delta in 1u64..=500,
    ) {
        prop_assume!(seed_a != seed_b);
        let seq_hi = seq_lo + seq_delta;
        let a_lo = signed_announcement(seed_a, "Zephyr", "wind", vec!["sky".to_owned()], Occupancy::HasRoom, Visibility::Listed, seq_lo, NOW + 3_600);
        let a_hi = signed_announcement(seed_a, "Zephyr", "wind", vec!["sky".to_owned()], Occupancy::HasRoom, Visibility::Listed, seq_hi, NOW + 3_600);
        let b_one = signed_announcement(seed_b, "Anchor", "sea", vec!["harbor".to_owned()], Occupancy::NearFull, Visibility::Listed, seq_lo, NOW + 3_600);

        let r1 = registry_list([1u8; 32], vec![a_lo, b_one]);
        let r2 = registry_list([2u8; 32], vec![a_hi]);

        // registry_offer returns Announcement for present world and Absent for unknown world.
        let key_a_bytes = SigningKey::from_bytes(&seed_a).verifying_key().to_bytes();
        prop_assert!(matches!(registry_offer(&r2, &key_a_bytes), Offer::Announcement(_)));
        let key_b_bytes = SigningKey::from_bytes(&seed_b).verifying_key().to_bytes();
        prop_assert_eq!(registry_offer(&r2, &key_b_bytes), Offer::Absent);

        let regs = [r1, r2];
        let rows = search(&regs, "", NOW);
        prop_assert_eq!(rows.len(), 2);
        prop_assert_eq!(rows[0].announcement.announcement.name.as_str(), "Anchor");
        prop_assert_eq!(rows[1].announcement.announcement.name.as_str(), "Zephyr");
        prop_assert_eq!(rows[1].announcement.announcement.seq, seq_hi);
    }

    #[test]
    fn prop_search_filtered_enforces_exact_occupancy_and_case_insensitive_text(
        seed_a in any::<[u8; 32]>(),
        seed_b in any::<[u8; 32]>(),
        occ_a in arb_occupancy(),
        occ_b in arb_occupancy(),
        filter_occ in arb_occupancy(),
    ) {
        prop_assume!(seed_a != seed_b);
        let a = signed_announcement(seed_a, "AlphaBay", "quiet cove", vec!["Sailing".to_owned()], occ_a, Visibility::Listed, 1, NOW + 3_600);
        let b = signed_announcement(seed_b, "BetaPeak", "mountain pass", vec!["Hiking".to_owned()], occ_b, Visibility::Listed, 1, NOW + 3_600);
        let reg = registry_list([9u8; 32], vec![a, b]);

        let reg_slice = [reg];
        let filtered = search_filtered(&reg_slice, "", Some(filter_occ), NOW);
        prop_assert!(filtered.iter().all(|e| e.announcement.announcement.occupancy == filter_occ));

        // Case-insensitive tag match works.
        let by_tag = search_filtered(&reg_slice, "  SAILING  ", None, NOW);
        prop_assert_eq!(by_tag.len(), 1);
        prop_assert_eq!(by_tag[0].announcement.announcement.name.as_str(), "AlphaBay");

        // `search` equals `search_filtered(..., None, ...)`.
        let all_a = search(&reg_slice, "alpha", NOW);
        let all_b = search_filtered(&reg_slice, "alpha", None, NOW);
        prop_assert_eq!(all_a.len(), all_b.len());
    }

    #[test]
    fn prop_layer_display_formats_invite_pkarr_and_8_hex_prefix_for_registry(
        key in any::<[u8; 32]>(),
    ) {
        prop_assert_eq!(Layer::Invite.to_string(), "invite link");
        prop_assert_eq!(Layer::Pkarr.to_string(), "pkarr");
        let expected = format!(
            "registry {:02x}{:02x}{:02x}{:02x}",
            key[0], key[1], key[2], key[3]
        );
        prop_assert_eq!(Layer::Registry(key).to_string(), expected);
    }
}
