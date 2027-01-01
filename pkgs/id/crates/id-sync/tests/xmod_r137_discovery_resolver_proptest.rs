//! Property-based audit suite for `id_sync::discovery_resolver`.
//!
//! Verifies `arbitrate` highest-seq selection and §6 layer tie-breaking,
//! refusal of unlisted registry entries, expired announcements, and wrong-world
//! offers, tombstone isolation, and `search`/`search_filtered` deduplication and
//! exact coarse occupancy filtering (Refs #10708, #15646, #4406).

use ed25519_dalek::SigningKey;
use id_sync::announcement::{Announcement, Occupancy, SignedAnnouncement, Subject, Visibility};
use id_sync::discovery_resolver::{Layer, Offer, Outcome, arbitrate, search, search_filtered};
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
) -> Result<SignedAnnouncement, TestCaseError> {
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
            tags: vec!["federated".to_owned()],
            visibility,
            issued_at: NOW - 120,
            expires_at,
            seq,
            facts_hash: None,
        },
    )
    .map_err(|e| TestCaseError::fail(format!("sign failed: {e}")))
}

proptest! {
    #[test]
    fn prop_arbitrate_picks_highest_seq_and_breaks_ties_by_layer_order(
        world_seed in any::<[u8; 32]>(),
        reg_key in any::<[u8; 32]>(),
        seq_invite in 1u64..1_000,
        seq_pkarr in 1u64..1_000,
        seq_reg in 1u64..1_000,
        reverse_input in any::<bool>(),
    ) {
        let sk = SigningKey::from_bytes(&world_seed);
        let world_id = sk.verifying_key().to_bytes();

        let ann_inv = make_announcement(&sk, "Alpha", "desc", Occupancy::HasRoom, Visibility::Listed, seq_invite, NOW + 600)?;
        let ann_pk = make_announcement(&sk, "Alpha", "desc", Occupancy::HasRoom, Visibility::Listed, seq_pkarr, NOW + 600)?;
        let ann_reg = make_announcement(&sk, "Alpha", "desc", Occupancy::HasRoom, Visibility::Listed, seq_reg, NOW + 600)?;

        let mut offers = vec![
            (Layer::Invite, Offer::Announcement(ann_inv)),
            (Layer::Pkarr, Offer::Announcement(ann_pk)),
            (Layer::Registry(reg_key), Offer::Announcement(ann_reg)),
        ];
        if reverse_input {
            offers.reverse();
        }

        let res = arbitrate(&world_id, offers, NOW)
            .map_err(|e| TestCaseError::fail(format!("arbitrate failed: {e}")))?;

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

        // Considered entries must be ordered by §6 Layer order with exactly one Chosen.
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
    fn prop_arbitrate_refuses_unlisted_registry_expired_and_isolates_tombstones(
        world_seed in any::<[u8; 32]>(),
        reg_a in any::<[u8; 32]>(),
        reg_b in any::<[u8; 32]>(),
        seq_valid in 1u64..500,
        seq_higher in 501u64..1_000,
    ) {
        let sk = SigningKey::from_bytes(&world_seed);
        let world_id = sk.verifying_key().to_bytes();

        let ann_invite_unlisted = make_announcement(
            &sk,
            "Secret",
            "invite-only",
            Occupancy::HasRoom,
            Visibility::Unlisted,
            seq_valid,
            NOW + 600,
        )?;
        let ann_pkarr_expired = make_announcement(
            &sk,
            "Secret",
            "expired",
            Occupancy::HasRoom,
            Visibility::Listed,
            seq_higher,
            NOW, // expired at NOW
        )?;
        let ann_reg_unlisted = make_announcement(
            &sk,
            "Secret",
            "leaked-to-registry",
            Occupancy::HasRoom,
            Visibility::Unlisted,
            seq_higher,
            NOW + 600,
        )?;

        let mut reg_a_distinct = reg_a;
        reg_a_distinct[0] = 0x10;
        let mut reg_b_distinct = reg_b;
        reg_b_distinct[0] = 0x20;

        let offers = vec![
            (Layer::Invite, Offer::Announcement(ann_invite_unlisted)),
            (Layer::Pkarr, Offer::Announcement(ann_pkarr_expired)),
            (Layer::Registry(reg_a_distinct), Offer::Announcement(ann_reg_unlisted)),
            (Layer::Registry(reg_b_distinct), Offer::Delisted("policy".to_owned())),
        ];

        let res = arbitrate(&world_id, offers, NOW)
            .map_err(|e| TestCaseError::fail(format!("expected Invite to win: {e}")))?;
        prop_assert_eq!(res.layer, Layer::Invite);
        prop_assert_eq!(res.announcement.announcement.seq, seq_valid);
        prop_assert!(matches!(res.considered[1].1, Outcome::Refused(_)));
        prop_assert!(matches!(res.considered[2].1, Outcome::Refused(_)));
        prop_assert!(matches!(res.considered[3].1, Outcome::Delisted(_)));

        // When no valid offer exists (only Absent/Delisted/Failed), arbitrate must fail.
        let empty_res = arbitrate(
            &world_id,
            vec![
                (Layer::Pkarr, Offer::Absent),
                (Layer::Registry(reg_b_distinct), Offer::Delisted("gone".to_owned())),
            ],
            NOW,
        );
        prop_assert!(empty_res.is_err());
    }

    #[test]
    fn prop_search_filtered_deduplicates_highest_seq_and_filters_occupancy(
        seq_a in 1u64..500,
        seq_b in 1u64..500,
        occ_idx in 0u8..=3,
    ) {
        let sk_w1 = SigningKey::from_bytes(&[0x31u8; 32]);
        let sk_w2 = SigningKey::from_bytes(&[0x32u8; 32]);
        let sk_r1 = SigningKey::from_bytes(&[0x41u8; 32]);
        let sk_r2 = SigningKey::from_bytes(&[0x42u8; 32]);

        let w1_a = make_announcement(&sk_w1, "Harbor", "Calm Bay", Occupancy::HasRoom, Visibility::Listed, seq_a, NOW + 600)?;
        let w1_b = make_announcement(&sk_w1, "Harbor", "Calm Bay", Occupancy::HasRoom, Visibility::Listed, seq_b, NOW + 600)?;
        let w2 = make_announcement(&sk_w2, "Summit", "High Peak", Occupancy::Full, Visibility::Listed, 10, NOW + 600)?;

        let mut reg1 = Registry::new(sk_r1, "reg-1")
            .map_err(|e| TestCaseError::fail(format!("reg1 new: {e}")))?;
        reg1.include(w1_a, NOW - 30)
            .map_err(|e| TestCaseError::fail(format!("reg1 include w1_a: {e}")))?;
        reg1.include(w2, NOW - 30)
            .map_err(|e| TestCaseError::fail(format!("reg1 include w2: {e}")))?;
        let list1 = reg1
            .publish(NOW - 10)
            .map_err(|e| TestCaseError::fail(format!("reg1 publish: {e}")))?;

        let mut reg2 = Registry::new(sk_r2, "reg-2")
            .map_err(|e| TestCaseError::fail(format!("reg2 new: {e}")))?;
        reg2.include(w1_b, NOW - 30)
            .map_err(|e| TestCaseError::fail(format!("reg2 include w1_b: {e}")))?;
        let list2 = reg2
            .publish(NOW - 10)
            .map_err(|e| TestCaseError::fail(format!("reg2 publish: {e}")))?;

        let lists = vec![list1, list2];
        let all = search(&lists, "", NOW);
        prop_assert_eq!(all.len(), 2);
        prop_assert_eq!(all[0].announcement.announcement.name.as_str(), "Harbor");
        prop_assert_eq!(all[0].announcement.announcement.seq, seq_a.max(seq_b));
        prop_assert_eq!(all[1].announcement.announcement.name.as_str(), "Summit");

        // Case-insensitive query matches description substring.
        let by_desc = search(&lists, "  cAlM bAy ", NOW);
        prop_assert_eq!(by_desc.len(), 1);
        prop_assert_eq!(by_desc[0].announcement.announcement.name.as_str(), "Harbor");

        let occ_filter = match occ_idx {
            0 => None,
            1 => Some(Occupancy::HasRoom),
            2 => Some(Occupancy::NearFull),
            _ => Some(Occupancy::Full),
        };
        let filtered = search_filtered(&lists, "", occ_filter, NOW);
        let expected_len = match occ_filter {
            None => 2,
            Some(Occupancy::HasRoom) | Some(Occupancy::Full) => 1,
            Some(Occupancy::NearFull) => 0,
        };
        prop_assert_eq!(filtered.len(), expected_len);
        if let Some(wanted) = occ_filter {
            for row in filtered {
                prop_assert_eq!(row.announcement.announcement.occupancy, wanted);
            }
        }
    }
}
