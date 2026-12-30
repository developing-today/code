//! Property-based tests for `id_sync::discovery_resolver` (Run 174 audit).
//!
//! Covers `Layer` ordering and `Display` formatting, `arbitrate` highest-seq
//! precedence and tie-breaking by §6 layer order, refusal of wrong-world,
//! expired, and unlisted-in-registry offers, and `search` / `search_filtered`
//! deduplication, occupancy filtering, and case-insensitive matching.
//!
//! Refs #10708, #15646, #4406.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ed25519_dalek::SigningKey;
use id_sync::announcement::{Announcement, Occupancy, SignedAnnouncement, Subject, Visibility};
use id_sync::discovery_resolver::{
    Layer, Offer, Outcome, Resolver, arbitrate, registry_offer, search, search_filtered,
};
use id_sync::registry::Registry;
use proptest::prelude::*;

const NOW: u64 = 1_763_500_000;

fn make_announcement(
    key: &SigningKey,
    name: &str,
    description: &str,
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
                node_id: [8_u8; 32],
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
    .unwrap()
}

fn arb_occupancy() -> impl Strategy<Value = Occupancy> {
    prop_oneof![
        Just(Occupancy::HasRoom),
        Just(Occupancy::NearFull),
        Just(Occupancy::Full),
    ]
}

#[test]
fn arbitrate_empty_offers_fails_cleanly() {
    let err = arbitrate(&[1_u8; 32], Vec::new(), NOW).unwrap_err();
    assert!(format!("{err:#}").contains("no discovery layer was asked"));
}

proptest! {
    #[test]
    fn layer_ordering_and_display_invariants(
        reg_a in any::<[u8; 32]>(),
        reg_b in any::<[u8; 32]>(),
    ) {
        let la = Layer::Registry(reg_a);
        let lb = Layer::Registry(reg_b);

        prop_assert!(Layer::Invite < Layer::Pkarr);
        prop_assert!(Layer::Pkarr < la);
        prop_assert_eq!(la.cmp(&lb), reg_a.cmp(&reg_b));
        prop_assert_eq!(format!("{}", Layer::Invite), "invite link");
        prop_assert_eq!(format!("{}", Layer::Pkarr), "pkarr");

        let formatted = format!("{la}");
        prop_assert!(formatted.starts_with("registry "));
        prop_assert_eq!(formatted.len(), 17);
    }

    #[test]
    fn arbitrate_picks_highest_seq_and_breaks_ties_by_layer_order(
        world_seed in any::<[u8; 32]>(),
        reg_key in any::<[u8; 32]>(),
        seq_invite in 0_u64..=10_000,
        seq_pkarr in 0_u64..=10_000,
        seq_reg in 0_u64..=10_000,
        reverse_input in any::<bool>(),
    ) {
        let key = SigningKey::from_bytes(&world_seed);
        let world_id = key.verifying_key().to_bytes();

        let ann_invite = make_announcement(
            &key,
            "Harbor",
            "quiet",
            Occupancy::HasRoom,
            Visibility::Listed,
            seq_invite,
            NOW + 3_600,
        );
        let ann_pkarr = make_announcement(
            &key,
            "Harbor",
            "quiet",
            Occupancy::HasRoom,
            Visibility::Listed,
            seq_pkarr,
            NOW + 3_600,
        );
        let ann_reg = make_announcement(
            &key,
            "Harbor",
            "quiet",
            Occupancy::HasRoom,
            Visibility::Listed,
            seq_reg,
            NOW + 3_600,
        );

        let mut offers = vec![
            (Layer::Invite, Offer::Announcement(ann_invite)),
            (Layer::Pkarr, Offer::Announcement(ann_pkarr)),
            (Layer::Registry(reg_key), Offer::Announcement(ann_reg)),
        ];
        if reverse_input {
            offers.reverse();
        }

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
        prop_assert!(res.considered.windows(2).all(|w| w[0].0 <= w[1].0));

        let chosen_count = res
            .considered
            .iter()
            .filter(|(_, outcome)| matches!(outcome, Outcome::Chosen))
            .count();
        prop_assert_eq!(chosen_count, 1);
    }

    #[test]
    fn arbitrate_refuses_wrong_world_expired_and_unlisted_registry_offers(
        world_seed in any::<[u8; 32]>(),
        other_seed in any::<[u8; 32]>(),
        reg_key in any::<[u8; 32]>(),
        seq in 1_u64..=1000,
    ) {
        let key = SigningKey::from_bytes(&world_seed);
        let other = SigningKey::from_bytes(&other_seed);
        let world_id = key.verifying_key().to_bytes();
        let other_id = other.verifying_key().to_bytes();
        prop_assume!(world_id != other_id);

        let wrong_world = make_announcement(
            &other,
            "Other",
            "wrong",
            Occupancy::HasRoom,
            Visibility::Listed,
            seq,
            NOW + 3_600,
        );
        let expired = make_announcement(
            &key,
            "Old",
            "expired",
            Occupancy::HasRoom,
            Visibility::Listed,
            seq,
            NOW,
        );
        let unlisted = make_announcement(
            &key,
            "Private",
            "unlisted",
            Occupancy::HasRoom,
            Visibility::Unlisted,
            seq,
            NOW + 3_600,
        );

        let err = arbitrate(
            &world_id,
            vec![
                (Layer::Invite, Offer::Announcement(wrong_world)),
                (Layer::Pkarr, Offer::Announcement(expired)),
                (Layer::Registry(reg_key), Offer::Announcement(unlisted.clone())),
            ],
            NOW,
        )
        .unwrap_err();
        let err_text = format!("{err:#}");
        prop_assert!(err_text.contains("no discovery layer served a valid announcement"));

        // The same unlisted announcement succeeds when offered via Invite.
        let res = arbitrate(
            &world_id,
            vec![(Layer::Invite, Offer::Announcement(unlisted))],
            NOW,
        )
        .unwrap();
        prop_assert_eq!(res.layer, Layer::Invite);
    }

    #[test]
    fn search_and_search_filtered_dedup_highest_seq_and_filter_occupancy(
        seq_a1 in 1_u64..=500,
        seq_a2 in 1_u64..=500,
        occ_a in arb_occupancy(),
        occ_b in arb_occupancy(),
        wanted_occ in arb_occupancy(),
    ) {
        let key_a = SigningKey::from_bytes(&[11_u8; 32]);
        let key_b = SigningKey::from_bytes(&[22_u8; 32]);
        let reg1_key = SigningKey::from_bytes(&[33_u8; 32]);
        let reg2_key = SigningKey::from_bytes(&[44_u8; 32]);

        let a1 = make_announcement(
            &key_a,
            "Alpha Bay",
            "Calm harbor",
            occ_a,
            Visibility::Listed,
            seq_a1,
            NOW + 3_600,
        );
        let a2 = make_announcement(
            &key_a,
            "Alpha Bay",
            "Calm harbor",
            occ_a,
            Visibility::Listed,
            seq_a2,
            NOW + 3_600,
        );
        let b1 = make_announcement(
            &key_b,
            "Beta Cove",
            "Busy market",
            occ_b,
            Visibility::Listed,
            10,
            NOW + 3_600,
        );

        let mut r1 = Registry::new(reg1_key, "r1").unwrap();
        r1.include(a1, NOW - 30).unwrap();
        r1.include(b1, NOW - 30).unwrap();
        let list1 = r1.publish(NOW - 10).unwrap();

        let mut r2 = Registry::new(reg2_key, "r2").unwrap();
        r2.include(a2, NOW - 30).unwrap();
        let list2 = r2.publish(NOW - 10).unwrap();

        let resolver = Resolver::new(None, vec![list1.clone(), list2.clone()]);
        prop_assert_eq!(resolver.registries().len(), 2);

        prop_assert!(matches!(
            registry_offer(&list1, &key_a.verifying_key().to_bytes()),
            Offer::Announcement(_)
        ));
        prop_assert_eq!(registry_offer(&list1, &[99_u8; 32]), Offer::Absent);

        let registries = [list1, list2];
        let all = search(&registries, "", NOW);
        prop_assert_eq!(all.len(), 2);
        prop_assert_eq!(all[0].announcement.announcement.name.as_str(), "Alpha Bay");
        prop_assert_eq!(
            all[0].announcement.announcement.seq,
            seq_a1.max(seq_a2)
        );
        prop_assert_eq!(all[1].announcement.announcement.name.as_str(), "Beta Cove");

        // Case-insensitive query matches Alpha Bay only.
        let alpha_only = search(&registries, "  aLpHa ", NOW);
        prop_assert_eq!(alpha_only.len(), 1);
        prop_assert_eq!(alpha_only[0].announcement.announcement.name.as_str(), "Alpha Bay");

        // Occupancy filter keeps only matching entries.
        let filtered = search_filtered(&registries, "", Some(wanted_occ), NOW);
        prop_assert!(filtered.len() <= all.len());
        for entry in &filtered {
            prop_assert_eq!(entry.announcement.announcement.occupancy, wanted_occ);
        }
    }
}
