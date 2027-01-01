//! Property-based tests for [`id_sync::discovery_resolver`] (`Refs #29141`, `Refs #10708`).
//!
//! Covers pure arbitration invariants (`arbitrate`), registry offer mapping
//! (`registry_offer`), and filtered registry search (`search` / `search_filtered`).

use ed25519_dalek::SigningKey;
use id_sync::announcement::{Announcement, Occupancy, SignedAnnouncement, Subject, Visibility};
use id_sync::discovery_resolver::{
    Layer, Offer, Outcome, arbitrate, registry_offer, search, search_filtered,
};
use id_sync::registry::{Registry, SignedRegistryList};
use proptest::prelude::*;

const NOW: u64 = 1_763_500_000;

fn make_key(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

fn sign_announcement(
    key: &SigningKey,
    name: &str,
    description: &str,
    tags: Vec<String>,
    occupancy: Occupancy,
    visibility: Visibility,
    seq: u64,
    expires_at: u64,
) -> Result<SignedAnnouncement, TestCaseError> {
    let ann = Announcement {
        world_id: key.verifying_key().to_bytes(),
        name: name.to_owned(),
        description: description.to_owned(),
        subject: Subject::Endpoint {
            node_id: [0x2a; 32],
            relay: None,
        },
        occupancy,
        tags,
        visibility,
        issued_at: NOW - 600,
        expires_at,
        seq,
        facts_hash: None,
    };
    SignedAnnouncement::sign(key, ann)
        .map_err(|err| TestCaseError::fail(format!("signing announcement failed: {err:#}")))
}

fn build_registry_list(
    reg_seed: u8,
    worlds: Vec<SignedAnnouncement>,
) -> Result<SignedRegistryList, TestCaseError> {
    let mut reg = Registry::new(make_key(reg_seed), "test-registry-policy")
        .map_err(|err| TestCaseError::fail(format!("registry init failed: {err:#}")))?;
    for world in worlds {
        reg.include(world, NOW - 30)
            .map_err(|err| TestCaseError::fail(format!("registry include failed: {err:#}")))?;
    }
    reg.publish(NOW - 10)
        .map_err(|err| TestCaseError::fail(format!("registry publish failed: {err:#}")))
}

fn arb_occupancy() -> impl Strategy<Value = Occupancy> {
    prop_oneof![
        Just(Occupancy::HasRoom),
        Just(Occupancy::NearFull),
        Just(Occupancy::Full),
    ]
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    #[test]
    fn arbitrate_highest_seq_wins_with_layer_tiebreak_regardless_of_input_order(
        world_seed in 1u8..=200u8,
        reg_seed in 201u8..=250u8,
        seq_invite in 1u64..=10_000u64,
        seq_pkarr in 1u64..=10_000u64,
        seq_reg in 1u64..=10_000u64,
        perm in 0usize..6usize,
    ) {
        let key = make_key(world_seed);
        let world_id = key.verifying_key().to_bytes();
        let reg_key = make_key(reg_seed).verifying_key().to_bytes();

        let ann_invite = sign_announcement(
            &key, "Harbor", "quiet world", vec!["sail".to_owned()],
            Occupancy::HasRoom, Visibility::Listed, seq_invite, NOW + 3_600,
        )?;
        let ann_pkarr = sign_announcement(
            &key, "Harbor", "quiet world", vec!["sail".to_owned()],
            Occupancy::HasRoom, Visibility::Listed, seq_pkarr, NOW + 3_600,
        )?;
        let ann_reg = sign_announcement(
            &key, "Harbor", "quiet world", vec!["sail".to_owned()],
            Occupancy::HasRoom, Visibility::Listed, seq_reg, NOW + 3_600,
        )?;

        let mut offers = vec![
            (Layer::Invite, Offer::Announcement(ann_invite)),
            (Layer::Pkarr, Offer::Announcement(ann_pkarr)),
            (Layer::Registry(reg_key), Offer::Announcement(ann_reg)),
        ];
        let order: [usize; 3] = match perm {
            0 => [0, 1, 2],
            1 => [0, 2, 1],
            2 => [1, 0, 2],
            3 => [1, 2, 0],
            4 => [2, 0, 1],
            _ => [2, 1, 0],
        };
        let permuted = vec![
            offers[order[0]].clone(),
            offers[order[1]].clone(),
            offers[order[2]].clone(),
        ];
        offers.clear();

        let res = arbitrate(&world_id, permuted, NOW)
            .map_err(|err| TestCaseError::fail(format!("arbitrate failed: {err:#}")))?;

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
            .filter(|(_, outcome)| matches!(outcome, Outcome::Chosen))
            .count();
        prop_assert_eq!(chosen_count, 1);

        for (layer, outcome) in &res.considered {
            if *layer == expected_layer {
                prop_assert_eq!(outcome, &Outcome::Chosen);
            } else {
                let expected_seq = match layer {
                    Layer::Invite => seq_invite,
                    Layer::Pkarr => seq_pkarr,
                    Layer::Registry(_) => seq_reg,
                };
                prop_assert_eq!(outcome, &Outcome::Superseded { seq: expected_seq });
            }
        }
    }

    #[test]
    fn arbitrate_refuses_unlisted_from_registry_but_accepts_from_invite_and_pkarr(
        world_seed in 1u8..=200u8,
        reg_seed in 201u8..=250u8,
        seq_direct in 1u64..=5_000u64,
        seq_bonus in 1u64..=5_000u64,
        use_pkarr in any::<bool>(),
    ) {
        let key = make_key(world_seed);
        let world_id = key.verifying_key().to_bytes();
        let reg_key = make_key(reg_seed).verifying_key().to_bytes();

        let direct_ann = sign_announcement(
            &key, "Private", "unlisted world", Vec::new(),
            Occupancy::HasRoom, Visibility::Unlisted, seq_direct, NOW + 3_600,
        )?;
        let fresher_reg_ann = sign_announcement(
            &key, "Private", "unlisted world", Vec::new(),
            Occupancy::HasRoom, Visibility::Unlisted, seq_direct + seq_bonus, NOW + 3_600,
        )?;

        let reg_only = arbitrate(
            &world_id,
            vec![(Layer::Registry(reg_key), Offer::Announcement(fresher_reg_ann.clone()))],
            NOW,
        );
        prop_assert!(reg_only.is_err());

        let direct_layer = if use_pkarr { Layer::Pkarr } else { Layer::Invite };
        let res = arbitrate(
            &world_id,
            vec![
                (Layer::Registry(reg_key), Offer::Announcement(fresher_reg_ann)),
                (direct_layer, Offer::Announcement(direct_ann)),
            ],
            NOW,
        )
        .map_err(|err| TestCaseError::fail(format!("arbitrate failed: {err:#}")))?;

        prop_assert_eq!(res.layer, direct_layer);
        prop_assert_eq!(res.announcement.announcement.seq, seq_direct);
        prop_assert!(matches!(res.considered[1].1, Outcome::Refused(_)));
    }

    #[test]
    fn arbitrate_refuses_wrong_world_id_and_expired_offers(
        world_seed in 1u8..=100u8,
        other_seed in 101u8..=200u8,
        reg_seed in 201u8..=250u8,
        seq_valid in 1u64..=1_000u64,
        seq_bad in 1_001u64..=5_000u64,
    ) {
        let key = make_key(world_seed);
        let other_key = make_key(other_seed);
        let world_id = key.verifying_key().to_bytes();
        let reg_key = make_key(reg_seed).verifying_key().to_bytes();

        let wrong_world = sign_announcement(
            &other_key, "Other", "wrong world", Vec::new(),
            Occupancy::HasRoom, Visibility::Listed, seq_bad, NOW + 3_600,
        )?;
        let expired = sign_announcement(
            &key, "Expired", "old world", Vec::new(),
            Occupancy::HasRoom, Visibility::Listed, seq_bad, NOW - 10,
        )?;
        let valid = sign_announcement(
            &key, "Live", "good world", Vec::new(),
            Occupancy::HasRoom, Visibility::Listed, seq_valid, NOW + 3_600,
        )?;

        let res = arbitrate(
            &world_id,
            vec![
                (Layer::Invite, Offer::Announcement(wrong_world)),
                (Layer::Pkarr, Offer::Announcement(expired)),
                (Layer::Registry(reg_key), Offer::Announcement(valid)),
            ],
            NOW,
        )
        .map_err(|err| TestCaseError::fail(format!("arbitrate failed: {err:#}")))?;

        prop_assert_eq!(res.layer, Layer::Registry(reg_key));
        prop_assert_eq!(res.announcement.announcement.seq, seq_valid);
        prop_assert!(matches!(res.considered[0].1, Outcome::Refused(_)));
        prop_assert!(matches!(res.considered[1].1, Outcome::Refused(_)));
        prop_assert_eq!(&res.considered[2].1, &Outcome::Chosen);
    }

    #[test]
    fn arbitrate_delisted_and_failed_never_void_other_layers(
        world_seed in 1u8..=200u8,
        reg_seed in 201u8..=250u8,
        seq in 1u64..=10_000u64,
        delist_reason in "[a-zA-Z0-9_-]{1,24}",
        fail_reason in "[a-zA-Z0-9_-]{1,24}",
    ) {
        let key = make_key(world_seed);
        let world_id = key.verifying_key().to_bytes();
        let reg_key = make_key(reg_seed).verifying_key().to_bytes();

        let valid = sign_announcement(
            &key, "Anchor", "reachable", Vec::new(),
            Occupancy::HasRoom, Visibility::Listed, seq, NOW + 3_600,
        )?;

        let res = arbitrate(
            &world_id,
            vec![
                (Layer::Registry(reg_key), Offer::Delisted(delist_reason.clone())),
                (Layer::Pkarr, Offer::Failed(fail_reason.clone())),
                (Layer::Invite, Offer::Announcement(valid)),
            ],
            NOW,
        )
        .map_err(|err| TestCaseError::fail(format!("arbitrate failed: {err:#}")))?;

        prop_assert_eq!(res.layer, Layer::Invite);
        prop_assert_eq!(&res.considered[0].1, &Outcome::Chosen);
        prop_assert_eq!(&res.considered[1].1, &Outcome::Failed(fail_reason));
        prop_assert_eq!(&res.considered[2].1, &Outcome::Delisted(delist_reason));

        let no_valid = arbitrate(
            &world_id,
            vec![
                (Layer::Pkarr, Offer::Absent),
                (Layer::Registry(reg_key), Offer::Delisted("removed".to_owned())),
            ],
            NOW,
        );
        prop_assert!(no_valid.is_err());
    }

    #[test]
    fn registry_offer_reflects_entry_tombstone_and_absent(
        world_seed in 1u8..=100u8,
        absent_seed in 101u8..=200u8,
        reg_seed in 201u8..=250u8,
        seq in 1u64..=1_000u64,
        reason_tag in "[a-z0-9]{1,16}",
    ) {
        let key = make_key(world_seed);
        let world_id = key.verifying_key().to_bytes();
        let absent_id = make_key(absent_seed).verifying_key().to_bytes();
        let reason = format!("policy-{reason_tag}");

        let ann = sign_announcement(
            &key, "Beacon", "listed world", vec!["mesh".to_owned()],
            Occupancy::HasRoom, Visibility::Listed, seq, NOW + 3_600,
        )?;

        let mut reg = Registry::new(make_key(reg_seed), "open")
            .map_err(|err| TestCaseError::fail(format!("registry init failed: {err:#}")))?;
        reg.include(ann.clone(), NOW - 30)
            .map_err(|err| TestCaseError::fail(format!("registry include failed: {err:#}")))?;
        let listed = reg.publish(NOW - 20)
            .map_err(|err| TestCaseError::fail(format!("registry publish failed: {err:#}")))?;

        prop_assert_eq!(registry_offer(&listed, &world_id), Offer::Announcement(ann));
        prop_assert_eq!(registry_offer(&listed, &absent_id), Offer::Absent);

        reg.delist(world_id, &reason, NOW - 15)
            .map_err(|err| TestCaseError::fail(format!("registry delist failed: {err:#}")))?;
        let delisted = reg.publish(NOW - 10)
            .map_err(|err| TestCaseError::fail(format!("registry publish failed: {err:#}")))?;

        prop_assert_eq!(registry_offer(&delisted, &world_id), Offer::Delisted(reason));
        prop_assert_eq!(registry_offer(&delisted, &absent_id), Offer::Absent);
    }

    #[test]
    fn search_filtered_dedups_highest_seq_filters_occupancy_and_sorts(
        seq_a_low in 1u64..=500u64,
        seq_a_delta in 1u64..=500u64,
        occ_a in arb_occupancy(),
        occ_b in arb_occupancy(),
        filter_occ in proptest::option::of(arb_occupancy()),
    ) {
        let key_a = make_key(11);
        let key_b = make_key(22);
        let seq_a_high = seq_a_low + seq_a_delta;

        let ann_a_low = sign_announcement(
            &key_a, "AlphaCove", "north bay", vec!["Dock".to_owned()],
            occ_a, Visibility::Listed, seq_a_low, NOW + 3_600,
        )?;
        let ann_a_high = sign_announcement(
            &key_a, "AlphaCove", "north bay", vec!["Dock".to_owned()],
            occ_a, Visibility::Listed, seq_a_high, NOW + 3_600,
        )?;
        let ann_b = sign_announcement(
            &key_b, "BetaRidge", "south bay", vec!["Trail".to_owned()],
            occ_b, Visibility::Listed, 7, NOW + 3_600,
        )?;

        let reg1 = build_registry_list(211, vec![ann_a_low, ann_b])?;
        let reg2 = build_registry_list(212, vec![ann_a_high])?;
        let regs = vec![reg1, reg2];

        let unfiltered_via_search = search(&regs, "  BAY ", NOW);
        let unfiltered_via_filtered = search_filtered(&regs, "  BAY ", None, NOW);
        prop_assert_eq!(unfiltered_via_search.len(), unfiltered_via_filtered.len());
        prop_assert_eq!(unfiltered_via_search.len(), 2);
        prop_assert_eq!(unfiltered_via_search[0].announcement.announcement.name.as_str(), "AlphaCove");
        prop_assert_eq!(unfiltered_via_search[0].announcement.announcement.seq, seq_a_high);
        prop_assert_eq!(unfiltered_via_search[1].announcement.announcement.name.as_str(), "BetaRidge");

        let filtered = search_filtered(&regs, "bay", filter_occ, NOW);
        for entry in &filtered {
            if let Some(wanted) = filter_occ {
                prop_assert_eq!(entry.announcement.announcement.occupancy, wanted);
            }
        }
        for pair in filtered.windows(2) {
            let a = &pair[0].announcement.announcement;
            let b = &pair[1].announcement.announcement;
            prop_assert!((&a.name, &a.world_id) <= (&b.name, &b.world_id));
        }

        let by_tag = search(&regs, "dOcK", NOW);
        prop_assert_eq!(by_tag.len(), 1);
        prop_assert_eq!(by_tag[0].announcement.announcement.world_id, key_a.verifying_key().to_bytes());
    }
}
