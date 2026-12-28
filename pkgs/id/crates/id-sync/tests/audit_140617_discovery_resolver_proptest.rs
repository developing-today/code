//! Property-based tests for `id_sync::discovery_resolver`.
//!
//! Covers `arbitrate` permutation invariance, highest-`seq` selection, strict
//! `Layer` tie-breaking (`Invite < Pkarr < Registry`), boundary expiry,
//! rejection of rogue/foreign/forged offers, and `registry_offer` / `search`
//! deduplication and deterministic ordering.
//!
//! Refs #10708, #15646, #6287.

use ed25519_dalek::SigningKey;
use id_sync::announcement::{Announcement, Occupancy, SignedAnnouncement, Subject, Visibility};
use id_sync::discovery_resolver::{
    Layer, Offer, Outcome, arbitrate, registry_offer, search,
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
) -> Result<SignedAnnouncement, TestCaseError> {
    let key = SigningKey::from_bytes(&world_seed);
    SignedAnnouncement::sign(
        &key,
        Announcement {
            world_id: key.verifying_key().to_bytes(),
            name: name.to_owned(),
            description: description.to_owned(),
            subject: Subject::Endpoint {
                node_id: [7; 32],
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
    .map_err(|err| TestCaseError::fail(format!("SignedAnnouncement::sign failed: {err}")))
}

fn make_registry(
    reg_byte: u8,
    entries: Vec<SignedAnnouncement>,
) -> Result<SignedRegistryList, TestCaseError> {
    let mut reg = Registry::new(SigningKey::from_bytes(&[reg_byte; 32]), "curated")
        .map_err(|err| TestCaseError::fail(format!("Registry::new failed: {err}")))?;
    for ann in entries {
        reg.include(ann, NOW - 30)
            .map_err(|err| TestCaseError::fail(format!("Registry::include failed: {err}")))?;
    }
    reg.publish(NOW - 10)
        .map_err(|err| TestCaseError::fail(format!("Registry::publish failed: {err}")))
}

fn occupancy_strategy() -> impl Strategy<Value = Occupancy> {
    prop_oneof![
        Just(Occupancy::HasRoom),
        Just(Occupancy::NearFull),
        Just(Occupancy::Full),
    ]
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    /// `arbitrate` is invariant to input offer ordering, always picks the
    /// highest valid `seq`, and breaks ties in canonical `Layer` order.
    #[test]
    fn prop_arbitrate_permutation_invariance_and_tie_breaking(
        world_seed in any::<[u8; 32]>(),
        seq_invite in 1_u64..=100_u64,
        seq_pkarr in 1_u64..=100_u64,
        seq_reg in 1_u64..=100_u64,
        reg_key in any::<[u8; 32]>(),
    ) {
        let world_id = SigningKey::from_bytes(&world_seed).verifying_key().to_bytes();
        let a_inv = make_signed(world_seed, "Harbor", "desc", Occupancy::HasRoom, vec![], Visibility::Listed, seq_invite)?;
        let a_pk = make_signed(world_seed, "Harbor", "desc", Occupancy::HasRoom, vec![], Visibility::Listed, seq_pkarr)?;
        let a_reg = make_signed(world_seed, "Harbor", "desc", Occupancy::HasRoom, vec![], Visibility::Listed, seq_reg)?;

        let forward = vec![
            (Layer::Invite, Offer::Announcement(a_inv.clone())),
            (Layer::Pkarr, Offer::Announcement(a_pk.clone())),
            (Layer::Registry(reg_key), Offer::Announcement(a_reg.clone())),
        ];
        let reversed = vec![
            (Layer::Registry(reg_key), Offer::Announcement(a_reg)),
            (Layer::Pkarr, Offer::Announcement(a_pk)),
            (Layer::Invite, Offer::Announcement(a_inv)),
        ];

        let res_fwd = arbitrate(&world_id, forward, NOW)
            .map_err(|err| TestCaseError::fail(format!("arbitrate forward failed: {err}")))?;
        let res_rev = arbitrate(&world_id, reversed, NOW)
            .map_err(|err| TestCaseError::fail(format!("arbitrate reversed failed: {err}")))?;

        let max_seq = seq_invite.max(seq_pkarr).max(seq_reg);
        let expected_layer = if seq_invite == max_seq {
            Layer::Invite
        } else if seq_pkarr == max_seq {
            Layer::Pkarr
        } else {
            Layer::Registry(reg_key)
        };

        prop_assert_eq!(res_fwd.layer, expected_layer);
        prop_assert_eq!(res_rev.layer, expected_layer);
        prop_assert_eq!(res_fwd.announcement.announcement.seq, max_seq);
        prop_assert_eq!(res_rev.announcement.announcement.seq, max_seq);
        prop_assert_eq!(res_fwd.considered.len(), 3);
        prop_assert_eq!(res_rev.considered.len(), 3);
        prop_assert_eq!(res_rev.considered[0].0, Layer::Invite);
        prop_assert_eq!(res_rev.considered[1].0, Layer::Pkarr);
        prop_assert_eq!(res_rev.considered[2].0, Layer::Registry(reg_key));

        let chosen_count = res_rev
            .considered
            .iter()
            .filter(|(_, outcome)| *outcome == Outcome::Chosen)
            .count();
        prop_assert_eq!(chosen_count, 1);
    }

    /// `arbitrate` refuses unlisted registry offers, foreign `world_id`s,
    /// tampered announcements, empty offer lists, and expired timestamps.
    #[test]
    fn prop_arbitrate_rejects_expired_foreign_unlisted_registry_and_forged(
        world_seed in any::<[u8; 32]>(),
        other_seed in any::<[u8; 32]>(),
        valid_seq in 1_u64..=50_u64,
    ) {
        prop_assume!(world_seed != other_seed);
        let world_id = SigningKey::from_bytes(&world_seed).verifying_key().to_bytes();

        // Empty offer list fails closed.
        prop_assert!(arbitrate(&world_id, Vec::new(), NOW).is_err());

        let valid = make_signed(world_seed, "Harbor", "desc", Occupancy::HasRoom, vec![], Visibility::Unlisted, valid_seq)?;
        let rogue_unlisted = make_signed(world_seed, "Harbor", "desc", Occupancy::HasRoom, vec![], Visibility::Unlisted, valid_seq + 100)?;
        let foreign = make_signed(other_seed, "Other", "desc", Occupancy::HasRoom, vec![], Visibility::Listed, valid_seq + 200)?;
        let mut forged = make_signed(world_seed, "Harbor", "desc", Occupancy::HasRoom, vec![], Visibility::Listed, valid_seq + 300)?;
        forged.announcement.seq = forged.announcement.seq.saturating_add(1);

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
        .map_err(|err| TestCaseError::fail(format!("arbitrate with valid fallback failed: {err}")))?;

        prop_assert_eq!(res.layer, Layer::Invite);
        prop_assert_eq!(res.announcement.clone(), valid.clone());
        prop_assert!(matches!(res.considered[1].1, Outcome::Refused(_)));
        prop_assert!(matches!(res.considered[2].1, Outcome::Refused(_)));
        prop_assert!(matches!(res.considered[3].1, Outcome::Refused(_)));

        // Boundary expiry: valid one second before expiry, refused at expiry.
        prop_assert!(
            arbitrate(&world_id, vec![(Layer::Invite, Offer::Announcement(valid.clone()))], NOW + 3_599).is_ok()
        );
        prop_assert!(
            arbitrate(&world_id, vec![(Layer::Invite, Offer::Announcement(valid))], NOW + 3_600).is_err()
        );
    }

    /// `registry_offer` distinguishes active, delisted, and absent worlds, and
    /// `search` deduplicates by highest `seq` and sorts canonically by name.
    #[test]
    fn prop_registry_offer_and_search_deduplication_and_query_filtering(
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

        let a_old = make_signed(world_a_seed, "alpha", "quiet cove", occ_a, vec!["calm".to_owned()], Visibility::Listed, seq_old)?;
        let a_new = make_signed(world_a_seed, "alpha", "quiet cove", occ_a, vec!["calm".to_owned()], Visibility::Listed, seq_new)?;
        let b_ann = make_signed(world_b_seed, "beta", "busy town", occ_b, vec!["lively".to_owned()], Visibility::Listed, 1)?;

        let reg1 = make_registry(1, vec![a_old, b_ann.clone()])?;
        let reg2 = make_registry(2, vec![a_new.clone()])?;

        let mut reg3_builder = Registry::new(SigningKey::from_bytes(&[3; 32]), "curated")
            .map_err(|err| TestCaseError::fail(format!("Registry::new failed: {err}")))?;
        reg3_builder
            .include(b_ann, NOW - 30)
            .map_err(|err| TestCaseError::fail(format!("Registry::include failed: {err}")))?;
        reg3_builder
            .delist(id_b, "archived", NOW - 20)
            .map_err(|err| TestCaseError::fail(format!("Registry::delist failed: {err}")))?;
        let reg3 = reg3_builder
            .publish(NOW - 10)
            .map_err(|err| TestCaseError::fail(format!("Registry::publish failed: {err}")))?;

        prop_assert_eq!(registry_offer(&reg2, &id_a), Offer::Announcement(a_new));
        prop_assert_eq!(registry_offer(&reg3, &id_b), Offer::Delisted("archived".to_owned()));
        prop_assert_eq!(registry_offer(&reg2, &id_b), Offer::Absent);

        let lists = vec![reg1, reg2, reg3];
        let all = search(&lists, "", NOW);
        prop_assert_eq!(all.len(), 2);
        prop_assert_eq!(all[0].announcement.announcement.name.as_str(), "alpha");
        prop_assert_eq!(all[0].announcement.announcement.seq, seq_new);
        prop_assert_eq!(all[1].announcement.announcement.name.as_str(), "beta");

        let only_alpha = search(&lists, "cove", NOW);
        prop_assert_eq!(only_alpha.len(), 1);
        prop_assert_eq!(only_alpha[0].announcement.announcement.name.as_str(), "alpha");

        let none_matched = search(&lists, "zzznomatch999", NOW);
        prop_assert!(none_matched.is_empty());
    }
}
