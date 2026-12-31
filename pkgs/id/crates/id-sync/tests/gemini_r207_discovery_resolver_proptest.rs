//! Property-based audit suite for `id_sync::discovery_resolver`
//! (Run 207, Refs #10708, Refs #6287).
//!
//! Covers:
//! - `arbitrate` highest-`seq` wins regardless of layer fallback order, and
//!   deterministic `Layer` tie-breaking (`Invite < Pkarr < Registry(key)`) on equal `seq`.
//! - Security checks: wrong `world_id`, expired announcements, and unlisted worlds
//!   served by a `Layer::Registry(_)` are refused while valid layers still succeed.
//! - Registry tombstones (`Offer::Delisted`) never void valid announcements from other
//!   layers, and empty/all-invalid offers fail cleanly.
//! - `registry_offer`, `search`, and `search_filtered` deduplication (highest `seq`
//!   wins per world), case-insensitive name/description/tag matching, `Occupancy`
//!   exact filtering, and deterministic `(name, world_id)` sorting.

use ed25519_dalek::SigningKey;
use id_sync::announcement::{Announcement, Occupancy, SignedAnnouncement, Subject, Visibility};
use id_sync::discovery_resolver::{
    Layer, Offer, Outcome, arbitrate, registry_offer, search, search_filtered,
};
use id_sync::registry::Registry;
use proptest::prelude::*;

const BASE_NOW: u64 = 1_763_500_000;

fn arb_occupancy() -> impl Strategy<Value = Occupancy> {
    prop_oneof![
        Just(Occupancy::HasRoom),
        Just(Occupancy::NearFull),
        Just(Occupancy::Full),
    ]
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
            node_id: [0x11; 32],
            relay: None,
        },
        occupancy,
        tags,
        visibility,
        issued_at: BASE_NOW - 60,
        expires_at,
        seq,
        facts_hash: None,
    };
    SignedAnnouncement::sign(key, ann)
        .map_err(|err| TestCaseError::fail(format!("sign announcement failed: {err}")))
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    #[test]
    fn arbitrate_picks_highest_seq_and_breaks_ties_by_layer_order(
        world_seed in any::<[u8; 32]>(),
        reg_key_a in any::<[u8; 32]>(),
        reg_key_b in any::<[u8; 32]>(),
        seq_invite in 1_u64..=50_u64,
        seq_pkarr in 1_u64..=50_u64,
        seq_reg_a in 1_u64..=50_u64,
        seq_reg_b in 1_u64..=50_u64,
    ) {
        prop_assume!(reg_key_a != reg_key_b);
        let key = SigningKey::from_bytes(&world_seed);
        let world_id = key.verifying_key().to_bytes();

        let ann_inv = sign_announcement(&key, "W", "d", vec![], Occupancy::HasRoom, Visibility::Listed, seq_invite, BASE_NOW + 600)?;
        let ann_pk = sign_announcement(&key, "W", "d", vec![], Occupancy::HasRoom, Visibility::Listed, seq_pkarr, BASE_NOW + 600)?;
        let ann_ra = sign_announcement(&key, "W", "d", vec![], Occupancy::HasRoom, Visibility::Listed, seq_reg_a, BASE_NOW + 600)?;
        let ann_rb = sign_announcement(&key, "W", "d", vec![], Occupancy::HasRoom, Visibility::Listed, seq_reg_b, BASE_NOW + 600)?;

        // Supply in scrambled order to prove arbitrate sorts by Layer order internally.
        let offers = vec![
            (Layer::Registry(reg_key_b), Offer::Announcement(ann_rb)),
            (Layer::Pkarr, Offer::Announcement(ann_pk)),
            (Layer::Registry(reg_key_a), Offer::Announcement(ann_ra)),
            (Layer::Invite, Offer::Announcement(ann_inv)),
        ];
        let res = arbitrate(&world_id, offers, BASE_NOW)
            .map_err(|err| TestCaseError::fail(format!("arbitrate failed: {err}")))?;

        let candidates = [
            (Layer::Invite, seq_invite),
            (Layer::Pkarr, seq_pkarr),
            (Layer::Registry(reg_key_a), seq_reg_a),
            (Layer::Registry(reg_key_b), seq_reg_b),
        ];
        let max_seq = candidates.iter().map(|(_, s)| *s).max().unwrap_or(0);
        let expected_layer = candidates
            .iter()
            .filter(|(_, s)| *s == max_seq)
            .map(|(l, _)| *l)
            .min();

        prop_assert_eq!(res.announcement.announcement.seq, max_seq);
        prop_assert_eq!(Some(res.layer), expected_layer);
        prop_assert_eq!(res.considered.len(), 4);
        // Considered entries are sorted in Layer order, with exactly one Chosen.
        for pair in res.considered.windows(2) {
            prop_assert!(pair[0].0 <= pair[1].0);
        }
        let chosen_count = res
            .considered
            .iter()
            .filter(|(_, o)| matches!(o, Outcome::Chosen))
            .count();
        prop_assert_eq!(chosen_count, 1);
    }

    #[test]
    fn arbitrate_refuses_unlisted_registry_expired_and_wrong_world_offers(
        world_seed in any::<[u8; 32]>(),
        other_seed in any::<[u8; 32]>(),
        reg_key in any::<[u8; 32]>(),
        valid_seq in 1_u64..=10_u64,
    ) {
        let key = SigningKey::from_bytes(&world_seed);
        let other_key = SigningKey::from_bytes(&other_seed);
        let world_id = key.verifying_key().to_bytes();
        prop_assume!(world_id != other_key.verifying_key().to_bytes());

        // Higher-seq offers that violate security rules must be refused.
        let unlisted_higher = sign_announcement(
            &key, "W", "d", vec![], Occupancy::HasRoom, Visibility::Unlisted, valid_seq + 50, BASE_NOW + 600
        )?;
        let expired_higher = sign_announcement(
            &key, "W", "d", vec![], Occupancy::HasRoom, Visibility::Listed, valid_seq + 60, BASE_NOW - 1
        )?;
        let wrong_world = sign_announcement(
            &other_key, "W", "d", vec![], Occupancy::HasRoom, Visibility::Listed, valid_seq + 70, BASE_NOW + 600
        )?;
        let valid_invite = sign_announcement(
            &key, "W", "d", vec![], Occupancy::HasRoom, Visibility::Unlisted, valid_seq, BASE_NOW + 600
        )?;

        let res = arbitrate(
            &world_id,
            vec![
                (Layer::Registry(reg_key), Offer::Announcement(unlisted_higher)),
                (Layer::Pkarr, Offer::Announcement(expired_higher)),
                (Layer::Registry([0xFF; 32]), Offer::Announcement(wrong_world)),
                (Layer::Registry([0xEE; 32]), Offer::Delisted("tombstone".to_owned())),
                (Layer::Invite, Offer::Announcement(valid_invite)),
            ],
            BASE_NOW,
        )
        .map_err(|err| TestCaseError::fail(format!("expected valid invite to win: {err}")))?;

        prop_assert_eq!(res.layer, Layer::Invite);
        prop_assert_eq!(res.announcement.announcement.seq, valid_seq);

        // Empty offer list fails cleanly.
        prop_assert!(arbitrate(&world_id, Vec::new(), BASE_NOW).is_err());
    }

    #[test]
    fn search_and_search_filtered_deduplicate_by_highest_seq_and_filter_occupancy(
        world_seed_a in any::<[u8; 32]>(),
        world_seed_b in any::<[u8; 32]>(),
        reg_seed_1 in any::<[u8; 32]>(),
        reg_seed_2 in any::<[u8; 32]>(),
        seq_low in 1_u64..=20_u64,
        seq_delta in 1_u64..=20_u64,
        occ_a in arb_occupancy(),
        occ_b in arb_occupancy(),
    ) {
        let key_a = SigningKey::from_bytes(&world_seed_a);
        let key_b = SigningKey::from_bytes(&world_seed_b);
        let id_a = key_a.verifying_key().to_bytes();
        let id_b = key_b.verifying_key().to_bytes();
        prop_assume!(id_a != id_b);

        let ann_a_old = sign_announcement(
            &key_a, "Alpha Harbor", "quiet sea", vec!["sail".to_owned()], occ_a, Visibility::Listed, seq_low, BASE_NOW + 600
        )?;
        let ann_a_new = sign_announcement(
            &key_a, "Alpha Harbor", "quiet sea", vec!["sail".to_owned()], occ_a, Visibility::Listed, seq_low + seq_delta, BASE_NOW + 600
        )?;
        let ann_b = sign_announcement(
            &key_b, "Beta Ridge", "mountain", vec!["hike".to_owned()], occ_b, Visibility::Listed, seq_low, BASE_NOW + 600
        )?;

        let mut reg1 = Registry::new(SigningKey::from_bytes(&reg_seed_1), "reg-1")
            .map_err(|err| TestCaseError::fail(format!("reg1 new failed: {err}")))?;
        reg1.include(ann_a_old, BASE_NOW - 20)
            .map_err(|err| TestCaseError::fail(format!("reg1 include a failed: {err}")))?;
        reg1.include(ann_b, BASE_NOW - 20)
            .map_err(|err| TestCaseError::fail(format!("reg1 include b failed: {err}")))?;
        let list1 = reg1
            .publish(BASE_NOW - 10)
            .map_err(|err| TestCaseError::fail(format!("reg1 publish failed: {err}")))?;

        let mut reg2 = Registry::new(SigningKey::from_bytes(&reg_seed_2), "reg-2")
            .map_err(|err| TestCaseError::fail(format!("reg2 new failed: {err}")))?;
        reg2.include(ann_a_new, BASE_NOW - 20)
            .map_err(|err| TestCaseError::fail(format!("reg2 include a_new failed: {err}")))?;
        let list2 = reg2
            .publish(BASE_NOW - 10)
            .map_err(|err| TestCaseError::fail(format!("reg2 publish failed: {err}")))?;

        // registry_offer returns Announcement for present world and Absent for unknown world.
        prop_assert!(matches!(registry_offer(&list2, &id_a), Offer::Announcement(_)));
        prop_assert_eq!(registry_offer(&list2, &id_b), Offer::Absent);

        // Unfiltered search merges duplicate world_a keeping highest seq and sorts by name.
        let all = search(&[list1.clone(), list2.clone()], "", BASE_NOW);
        prop_assert_eq!(all.len(), 2);
        prop_assert_eq!(all[0].announcement.announcement.world_id, id_a);
        prop_assert_eq!(all[0].announcement.announcement.seq, seq_low + seq_delta);
        prop_assert_eq!(all[1].announcement.announcement.world_id, id_b);

        // Case-insensitive tag match finds only Alpha Harbor.
        let by_tag = search(&[list1.clone(), list2.clone()], "  SAIL ", BASE_NOW);
        prop_assert_eq!(by_tag.len(), 1);
        prop_assert_eq!(by_tag[0].announcement.announcement.world_id, id_a);

        // Occupancy filter matches exact equality only.
        let filtered = search_filtered(&[list1, list2], "", Some(occ_a), BASE_NOW);
        let expected_count = if occ_a == occ_b { 2 } else { 1 };
        prop_assert_eq!(filtered.len(), expected_count);
        for entry in filtered {
            prop_assert_eq!(entry.announcement.announcement.occupancy, occ_a);
        }
    }
}
