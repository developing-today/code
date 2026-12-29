//! Property-based tests for `id_sync::discovery_resolver` covering §6 layer
//! ordering, `arbitrate` highest-sequence selection, tie-breaking, permutation
//! invariance, fail-closed refusal of wrong-world/expired/unlisted registry
//! offers, and all-absent/empty error paths (Refs #4406, Refs #20785).

use ed25519_dalek::SigningKey;
use id_sync::announcement::{Announcement, Occupancy, SignedAnnouncement, Subject, Visibility};
use id_sync::discovery_resolver::{Layer, Offer, Outcome, arbitrate};
use proptest::prelude::*;

fn make_signed(
    key: &SigningKey,
    seq: u64,
    visibility: Visibility,
    issued_at: u64,
    expires_at: u64,
) -> Result<SignedAnnouncement, String> {
    let world_id = key.verifying_key().to_bytes();
    let ann = Announcement {
        world_id,
        name: String::from("World"),
        description: String::from("Test world"),
        subject: Subject::Endpoint {
            node_id: world_id,
            relay: None,
        },
        occupancy: Occupancy::HasRoom,
        tags: Vec::new(),
        visibility,
        issued_at,
        expires_at,
        seq,
        facts_hash: None,
    };
    SignedAnnouncement::sign(key, ann).map_err(|err| format!("{err}"))
}

proptest! {
    #[test]
    fn layer_ordering_follows_section_6_and_display_is_non_empty(
        reg_a in any::<[u8; 32]>(),
        reg_b in any::<[u8; 32]>(),
    ) {
        prop_assert!(Layer::Invite < Layer::Pkarr);
        prop_assert!(Layer::Pkarr < Layer::Registry(reg_a));
        prop_assert!(Layer::Invite < Layer::Registry(reg_a));
        prop_assert_eq!(Layer::Registry(reg_a).cmp(&Layer::Registry(reg_b)), reg_a.cmp(&reg_b));

        prop_assert_eq!(format!("{}", Layer::Invite), "invite link");
        prop_assert_eq!(format!("{}", Layer::Pkarr), "pkarr");
        let reg_str = format!("{}", Layer::Registry(reg_a));
        prop_assert!(reg_str.starts_with("registry "));
        prop_assert_eq!(reg_str.len(), "registry ".len() + 8);
    }

    #[test]
    fn arbitrate_picks_highest_seq_and_breaks_ties_by_layer_order_regardless_of_input_order(
        seed in any::<[u8; 32]>(),
        reg_key in any::<[u8; 32]>(),
        seq_invite in 1_u64..50_u64,
        seq_pkarr in 1_u64..50_u64,
        seq_reg in 1_u64..50_u64,
        reverse_input in any::<bool>(),
    ) {
        let key = SigningKey::from_bytes(&seed);
        let world_id = key.verifying_key().to_bytes();
        let now = 1_700_000_100_u64;
        let issued = 1_700_000_000_u64;
        let expires = 1_700_003_600_u64;

        let ann_invite = match make_signed(&key, seq_invite, Visibility::Listed, issued, expires) {
            Ok(a) => a,
            Err(err) => {
                prop_assert!(false, "sign invite failed: {err}");
                unreachable!()
            }
        };
        let ann_pkarr = match make_signed(&key, seq_pkarr, Visibility::Listed, issued, expires) {
            Ok(a) => a,
            Err(err) => {
                prop_assert!(false, "sign pkarr failed: {err}");
                unreachable!()
            }
        };
        let ann_reg = match make_signed(&key, seq_reg, Visibility::Listed, issued, expires) {
            Ok(a) => a,
            Err(err) => {
                prop_assert!(false, "sign registry failed: {err}");
                unreachable!()
            }
        };

        let mut offers = vec![
            (Layer::Invite, Offer::Announcement(ann_invite)),
            (Layer::Pkarr, Offer::Announcement(ann_pkarr)),
            (Layer::Registry(reg_key), Offer::Announcement(ann_reg)),
        ];
        if reverse_input {
            offers.reverse();
        }

        let res = match arbitrate(&world_id, offers, now) {
            Ok(r) => r,
            Err(err) => {
                prop_assert!(false, "arbitrate failed: {err}");
                unreachable!()
            }
        };

        let max_seq = seq_invite.max(seq_pkarr).max(seq_reg);
        let expected_layer = if seq_invite == max_seq {
            Layer::Invite
        } else if seq_pkarr == max_seq {
            Layer::Pkarr
        } else {
            Layer::Registry(reg_key)
        };

        prop_assert_eq!(res.layer, expected_layer);
        prop_assert_eq!(res.announcement.announcement.seq, max_seq);
        prop_assert_eq!(res.considered.len(), 3);
        // Considered entries are always sorted in §6 layer order.
        prop_assert_eq!(res.considered[0].0, Layer::Invite);
        prop_assert_eq!(res.considered[1].0, Layer::Pkarr);
        prop_assert_eq!(res.considered[2].0, Layer::Registry(reg_key));

        let chosen_count = res
            .considered
            .iter()
            .filter(|(_, outcome)| *outcome == Outcome::Chosen)
            .count();
        prop_assert_eq!(chosen_count, 1);
    }

    #[test]
    fn arbitrate_refuses_unlisted_from_registry_but_accepts_from_pkarr(
        seed in any::<[u8; 32]>(),
        reg_key in any::<[u8; 32]>(),
        seq_pkarr in 1_u64..50_u64,
        seq_reg in 51_u64..100_u64,
    ) {
        let key = SigningKey::from_bytes(&seed);
        let world_id = key.verifying_key().to_bytes();
        let now = 1_700_000_100_u64;
        let issued = 1_700_000_000_u64;
        let expires = 1_700_003_600_u64;

        let ann_pkarr = match make_signed(&key, seq_pkarr, Visibility::Unlisted, issued, expires) {
            Ok(a) => a,
            Err(err) => {
                prop_assert!(false, "sign pkarr failed: {err}");
                unreachable!()
            }
        };
        // Even with a higher seq, an Unlisted world offered by a Registry must be refused.
        let ann_reg = match make_signed(&key, seq_reg, Visibility::Unlisted, issued, expires) {
            Ok(a) => a,
            Err(err) => {
                prop_assert!(false, "sign reg failed: {err}");
                unreachable!()
            }
        };

        let res = match arbitrate(
            &world_id,
            vec![
                (Layer::Pkarr, Offer::Announcement(ann_pkarr)),
                (Layer::Registry(reg_key), Offer::Announcement(ann_reg)),
            ],
            now,
        ) {
            Ok(r) => r,
            Err(err) => {
                prop_assert!(false, "arbitrate failed: {err}");
                unreachable!()
            }
        };
        prop_assert_eq!(res.layer, Layer::Pkarr);
        prop_assert_eq!(res.announcement.announcement.seq, seq_pkarr);
        prop_assert!(matches!(res.considered[1].1, Outcome::Refused(_)));
    }

    #[test]
    fn arbitrate_refuses_wrong_world_and_expired_offers(
        seed_a in any::<[u8; 32]>(),
        seed_b in any::<[u8; 32]>(),
        seq in 1_u64..100_u64,
    ) {
        let key_a = SigningKey::from_bytes(&seed_a);
        let key_b = SigningKey::from_bytes(&seed_b);
        let world_a = key_a.verifying_key().to_bytes();
        let world_b = key_b.verifying_key().to_bytes();
        prop_assume!(world_a != world_b);

        let issued = 1_700_000_000_u64;
        let expires = 1_700_003_600_u64;
        let ann_b = match make_signed(&key_b, seq, Visibility::Listed, issued, expires) {
            Ok(a) => a,
            Err(err) => {
                prop_assert!(false, "sign failed: {err}");
                unreachable!()
            }
        };
        // Wrong world_id must fail.
        prop_assert!(arbitrate(&world_a, vec![(Layer::Invite, Offer::Announcement(ann_b))], issued + 10).is_err());

        // Expired announcement must fail at expires_at + 1.
        let ann_a = match make_signed(&key_a, seq, Visibility::Listed, issued, expires) {
            Ok(a) => a,
            Err(err) => {
                prop_assert!(false, "sign failed: {err}");
                unreachable!()
            }
        };
        prop_assert!(arbitrate(&world_a, vec![(Layer::Invite, Offer::Announcement(ann_a))], expires + 1).is_err());
    }

    #[test]
    fn arbitrate_fails_cleanly_when_empty_or_no_valid_offer(
        world_id in any::<[u8; 32]>(),
        reg_key in any::<[u8; 32]>(),
        now in any::<u64>(),
    ) {
        prop_assert!(arbitrate(&world_id, Vec::new(), now).is_err());
        prop_assert!(
            arbitrate(
                &world_id,
                vec![
                    (Layer::Invite, Offer::Absent),
                    (Layer::Pkarr, Offer::Failed(String::from("timeout"))),
                    (Layer::Registry(reg_key), Offer::Delisted(String::from("spam"))),
                ],
                now,
            )
            .is_err()
        );
    }
}
