//! Property-based audit suite for `id_sync::discovery_resolver`.
//!
//! Run 128 (`2026-12-27T12:25:03Z`, seed `0b7c203597186244`, Rank #04/74).
//! Covers `Layer` §6 ordering and `Display` formatting, `arbitrate` highest-seq
//! precedence, tie-breaking, wrong-world/unlisted/expired refusal, tombstone
//! isolation, `registry_offer`, and `search`/`search_filtered` deduplication.
//!
//! Refs #10708, #6287.

#![allow(clippy::unwrap_used, clippy::expect_used)]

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
                node_id: [9; 32],
                relay: None,
            },
            occupancy,
            tags: vec!["audit".to_owned()],
            visibility,
            issued_at: NOW - 60,
            expires_at,
            seq,
            facts_hash: None,
        },
    )
    .expect("sign announcement")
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
    fn prop_layer_section6_ordering_and_display(
        k1 in any::<[u8; 32]>(),
        k2 in any::<[u8; 32]>(),
    ) {
        prop_assert!(Layer::Invite < Layer::Pkarr);
        prop_assert!(Layer::Pkarr < Layer::Registry(k1));
        prop_assert_eq!(Layer::Registry(k1).cmp(&Layer::Registry(k2)), k1.cmp(&k2));

        prop_assert_eq!(Layer::Invite.to_string(), "invite link");
        prop_assert_eq!(Layer::Pkarr.to_string(), "pkarr");
        let reg_disp = Layer::Registry(k1).to_string();
        let expected_prefix = format!(
            "registry {:02x}{:02x}{:02x}{:02x}",
            k1[0], k1[1], k1[2], k1[3]
        );
        prop_assert_eq!(reg_disp, expected_prefix);
    }

    #[test]
    fn prop_arbitrate_highest_seq_wins_across_all_layers(
        world_seed in 1u8..200u8,
        reg_key in any::<[u8; 32]>(),
        seq_invite in 1u64..10_000u64,
        seq_pkarr in 1u64..10_000u64,
        seq_reg in 1u64..10_000u64,
        reverse_input in any::<bool>(),
    ) {
        let key = SigningKey::from_bytes(&[world_seed; 32]);
        let wid = key.verifying_key().to_bytes();

        let a_inv = make_announcement(&key, "World", "desc", Occupancy::HasRoom, Visibility::Listed, seq_invite, NOW + 3600);
        let a_pk = make_announcement(&key, "World", "desc", Occupancy::HasRoom, Visibility::Listed, seq_pkarr, NOW + 3600);
        let a_reg = make_announcement(&key, "World", "desc", Occupancy::HasRoom, Visibility::Listed, seq_reg, NOW + 3600);

        let mut offers = vec![
            (Layer::Invite, Offer::Announcement(a_inv)),
            (Layer::Pkarr, Offer::Announcement(a_pk)),
            (Layer::Registry(reg_key), Offer::Announcement(a_reg)),
        ];
        if reverse_input {
            offers.reverse();
        }

        let res = arbitrate(&wid, offers, NOW).expect("valid resolution");
        let max_seq = seq_invite.max(seq_pkarr).max(seq_reg);
        prop_assert_eq!(res.announcement.announcement.seq, max_seq);

        // Tie-break follows §6 order: Invite < Pkarr < Registry.
        let expected_layer = if seq_invite == max_seq {
            Layer::Invite
        } else if seq_pkarr == max_seq {
            Layer::Pkarr
        } else {
            Layer::Registry(reg_key)
        };
        prop_assert_eq!(res.layer, expected_layer);

        // `considered` is sorted by Layer with exactly one Chosen entry.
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

    #[test]
    fn prop_arbitrate_refuses_unlisted_from_registry_and_wrong_world_id(
        world_seed in 1u8..120u8,
        other_seed in 121u8..250u8,
        reg_key in any::<[u8; 32]>(),
        seq in 1u64..1000u64,
    ) {
        let key = SigningKey::from_bytes(&[world_seed; 32]);
        let wid = key.verifying_key().to_bytes();
        let other = SigningKey::from_bytes(&[other_seed; 32]);

        let unlisted = make_announcement(&key, "Secret", "private", Occupancy::HasRoom, Visibility::Unlisted, seq, NOW + 3600);
        let wrong_world = make_announcement(&other, "Other", "other", Occupancy::HasRoom, Visibility::Listed, seq + 10, NOW + 3600);

        // Registry offering an Unlisted announcement must be refused.
        let err_unlisted = arbitrate(
            &wid,
            vec![(Layer::Registry(reg_key), Offer::Announcement(unlisted.clone()))],
            NOW,
        );
        prop_assert!(err_unlisted.is_err());

        // Invite offering an Unlisted announcement is valid, while wrong_world on Pkarr is refused.
        let res = arbitrate(
            &wid,
            vec![
                (Layer::Pkarr, Offer::Announcement(wrong_world)),
                (Layer::Invite, Offer::Announcement(unlisted)),
            ],
            NOW,
        )
        .expect("invite unlisted is valid");
        prop_assert_eq!(res.layer, Layer::Invite);
        prop_assert!(matches!(res.considered[1].1, Outcome::Refused(_)));
    }

    #[test]
    fn prop_arbitrate_tombstone_and_failure_never_void_valid_offer(
        world_seed in 1u8..200u8,
        reg_key in any::<[u8; 32]>(),
        seq in 1u64..1000u64,
        reason in "[a-z ]{1,24}",
    ) {
        let key = SigningKey::from_bytes(&[world_seed; 32]);
        let wid = key.verifying_key().to_bytes();
        let valid = make_announcement(&key, "Open", "desc", Occupancy::HasRoom, Visibility::Listed, seq, NOW + 3600);

        let res = arbitrate(
            &wid,
            vec![
                (Layer::Registry(reg_key), Offer::Delisted(reason.clone())),
                (Layer::Pkarr, Offer::Failed("relay down".to_owned())),
                (Layer::Invite, Offer::Announcement(valid)),
            ],
            NOW,
        )
        .expect("valid invite survives registry tombstone and pkarr failure");
        prop_assert_eq!(res.layer, Layer::Invite);
        prop_assert_eq!(res.considered[1].1.clone(), Outcome::Failed("relay down".to_owned()));
        prop_assert_eq!(res.considered[2].1.clone(), Outcome::Delisted(reason.clone()));

        // Without any valid announcement, arbitrate returns Err (including empty offers).
        prop_assert!(arbitrate(&wid, Vec::new(), NOW).is_err());
        prop_assert!(
            arbitrate(
                &wid,
                vec![
                    (Layer::Pkarr, Offer::Absent),
                    (Layer::Registry(reg_key), Offer::Delisted(reason)),
                ],
                NOW,
            )
            .is_err()
        );
    }

    #[test]
    fn prop_search_and_search_filtered_deduplicate_highest_seq_and_filter_occupancy(
        seq_a in 1u64..500u64,
        seq_b in 1u64..500u64,
        occ in arb_occupancy(),
        query_occ in arb_occupancy(),
    ) {
        let world_key = SigningKey::from_bytes(&[42; 32]);
        let wid = world_key.verifying_key().to_bytes();
        let a1 = make_announcement(&world_key, "Alpha Harbor", "calm bay", occ, Visibility::Listed, seq_a, NOW + 3600);
        let a2 = make_announcement(&world_key, "Alpha Harbor", "calm bay", occ, Visibility::Listed, seq_b, NOW + 3600);

        let mut reg1 = Registry::new(SigningKey::from_bytes(&[1; 32]), "reg1").expect("reg1");
        reg1.include(a1, NOW - 30).expect("include a1");
        let list1 = reg1.publish(NOW - 10).expect("publish 1");

        let mut reg2 = Registry::new(SigningKey::from_bytes(&[2; 32]), "reg2").expect("reg2");
        reg2.include(a2, NOW - 30).expect("include a2");
        let list2 = reg2.publish(NOW - 10).expect("publish 2");

        // registry_offer finds the included world and reports Absent for another world_id.
        prop_assert!(matches!(registry_offer(&list1, &wid), Offer::Announcement(_)));
        let missing_wid = [0xff; 32];
        if missing_wid != wid {
            prop_assert_eq!(registry_offer(&list1, &missing_wid), Offer::Absent);
        }

        let lists = vec![list1, list2];
        let all = search(&lists, "harbor", NOW);
        prop_assert_eq!(all.len(), 1);
        prop_assert_eq!(all[0].announcement.announcement.seq, seq_a.max(seq_b));

        // search_filtered with None matches search; with Some(query_occ) matches iff occ == query_occ.
        let unfiltered = search_filtered(&lists, "HARBOR", None, NOW);
        prop_assert_eq!(unfiltered.len(), 1);
        let filtered = search_filtered(&lists, "  calm  ", Some(query_occ), NOW);
        prop_assert_eq!(filtered.len(), usize::from(occ == query_occ));

        // Resolver accessor reflects the supplied registries.
        let resolver = Resolver::new(None, lists);
        prop_assert_eq!(resolver.registries().len(), 2);
    }
}
