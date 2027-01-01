//! Property-based tests for `id_sync::discovery_resolver` (Crate Audit 1A).
//!
//! Verifies layer ordering and `Display` formatting, arbitration by highest
//! sequence number with deterministic layer tie-breaking, refusal of expired,
//! wrong-world, or unlisted-registry offers, and preservation of non-winning
//! outcomes.

use ed25519_dalek::SigningKey;
use id_sync::announcement::{Announcement, Occupancy, SignedAnnouncement, Subject, Visibility};
use id_sync::discovery_resolver::{Layer, Offer, Outcome, arbitrate};
use proptest::prelude::*;

const BASE_NOW: u64 = 1_763_500_000;

fn make_announcement(
    key: &SigningKey,
    seq: u64,
    visibility: Visibility,
    expires_at: u64,
) -> Announcement {
    Announcement {
        world_id: key.verifying_key().to_bytes(),
        name: "Harbor".to_owned(),
        description: "audit world".to_owned(),
        subject: Subject::Endpoint {
            node_id: [9_u8; 32],
            relay: None,
        },
        occupancy: Occupancy::HasRoom,
        tags: vec!["audit".to_owned()],
        visibility,
        issued_at: BASE_NOW.saturating_sub(60),
        expires_at,
        seq,
        facts_hash: None,
    }
}

fn sign_announcement(
    key: &SigningKey,
    seq: u64,
    visibility: Visibility,
    expires_at: u64,
) -> Result<SignedAnnouncement, TestCaseError> {
    SignedAnnouncement::sign(key, make_announcement(key, seq, visibility, expires_at))
        .map_err(|err| TestCaseError::fail(format!("sign failed: {err}")))
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn layer_ordering_and_display_invariants(
        key_a in prop::array::uniform32(any::<u8>()),
        key_b in prop::array::uniform32(any::<u8>()),
    ) {
        let reg_a = Layer::Registry(key_a);
        let reg_b = Layer::Registry(key_b);

        prop_assert!(Layer::Invite < Layer::Pkarr);
        prop_assert!(Layer::Pkarr < reg_a);
        prop_assert_eq!(reg_a.cmp(&reg_b), key_a.cmp(&key_b));

        prop_assert_eq!(format!("{}", Layer::Invite), "invite link");
        prop_assert_eq!(format!("{}", Layer::Pkarr), "pkarr");

        let expected_reg = format!(
            "registry {:02x}{:02x}{:02x}{:02x}",
            key_a[0], key_a[1], key_a[2], key_a[3]
        );
        prop_assert_eq!(format!("{reg_a}"), expected_reg);
    }

    #[test]
    fn arbitrate_picks_highest_seq_and_breaks_ties_by_layer(
        world_seed in prop::array::uniform32(any::<u8>()),
        reg_key in prop::array::uniform32(any::<u8>()),
        seq_invite in 1_u64..=10_000_u64,
        seq_pkarr in 1_u64..=10_000_u64,
        seq_registry in 1_u64..=10_000_u64,
        reverse_input in any::<bool>(),
    ) {
        let world_key = SigningKey::from_bytes(&world_seed);
        let world_id = world_key.verifying_key().to_bytes();
        let expires = BASE_NOW.saturating_add(3_600);

        let a_invite = sign_announcement(&world_key, seq_invite, Visibility::Listed, expires)?;
        let a_pkarr = sign_announcement(&world_key, seq_pkarr, Visibility::Listed, expires)?;
        let a_registry = sign_announcement(&world_key, seq_registry, Visibility::Listed, expires)?;

        let mut offers = vec![
            (Layer::Registry(reg_key), Offer::Announcement(a_registry)),
            (Layer::Invite, Offer::Announcement(a_invite)),
            (Layer::Pkarr, Offer::Announcement(a_pkarr)),
        ];
        if reverse_input {
            offers.reverse();
        }

        let res = arbitrate(&world_id, offers, BASE_NOW)
            .map_err(|err| TestCaseError::fail(format!("arbitrate failed: {err}")))?;

        let max_seq = seq_invite.max(seq_pkarr).max(seq_registry);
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
                    Layer::Registry(_) => seq_registry,
                };
                prop_assert_eq!(outcome, &Outcome::Superseded { seq: expected_seq });
            }
        }
    }

    #[test]
    fn arbitrate_refuses_expired_wrong_world_and_unlisted_registry_offers(
        world_seed in prop::array::uniform32(any::<u8>()),
        other_seed in prop::array::uniform32(any::<u8>()),
        reg_key in prop::array::uniform32(any::<u8>()),
        valid_seq in 1_u64..=1_000_u64,
        higher_seq_delta in 1_u64..=1_000_u64,
    ) {
        prop_assume!(world_seed != other_seed);
        let world_key = SigningKey::from_bytes(&world_seed);
        let other_key = SigningKey::from_bytes(&other_seed);
        let world_id = world_key.verifying_key().to_bytes();

        let valid_invite = sign_announcement(
            &world_key,
            valid_seq,
            Visibility::Unlisted,
            BASE_NOW.saturating_add(3_600),
        )?;
        let higher_seq = valid_seq.saturating_add(higher_seq_delta);
        let expired_pkarr = sign_announcement(
            &world_key,
            higher_seq,
            Visibility::Listed,
            BASE_NOW,
        )?;
        let unlisted_registry = sign_announcement(
            &world_key,
            higher_seq.saturating_add(1),
            Visibility::Unlisted,
            BASE_NOW.saturating_add(3_600),
        )?;
        let wrong_world_registry = sign_announcement(
            &other_key,
            higher_seq.saturating_add(2),
            Visibility::Listed,
            BASE_NOW.saturating_add(3_600),
        )?;

        let mut reg_key_2 = reg_key;
        reg_key_2[0] = reg_key_2[0].wrapping_add(1);

        let res = arbitrate(
            &world_id,
            vec![
                (Layer::Invite, Offer::Announcement(valid_invite)),
                (Layer::Pkarr, Offer::Announcement(expired_pkarr)),
                (Layer::Registry(reg_key), Offer::Announcement(unlisted_registry)),
                (Layer::Registry(reg_key_2), Offer::Announcement(wrong_world_registry)),
            ],
            BASE_NOW,
        )
        .map_err(|err| TestCaseError::fail(format!("arbitrate failed: {err}")))?;

        prop_assert_eq!(res.layer, Layer::Invite);
        prop_assert_eq!(res.announcement.announcement.seq, valid_seq);
        for (layer, outcome) in &res.considered {
            if *layer == Layer::Invite {
                prop_assert_eq!(outcome, &Outcome::Chosen);
            } else {
                prop_assert!(matches!(outcome, Outcome::Refused(_)));
            }
        }
    }

    #[test]
    fn arbitrate_preserves_non_announcement_outcomes_and_fails_without_valid_offer(
        world_seed in prop::array::uniform32(any::<u8>()),
        reg_key in prop::array::uniform32(any::<u8>()),
        reason in "[a-z ]{1,24}",
    ) {
        let world_key = SigningKey::from_bytes(&world_seed);
        let world_id = world_key.verifying_key().to_bytes();

        prop_assert!(arbitrate(&world_id, Vec::new(), BASE_NOW).is_err());

        let no_valid = arbitrate(
            &world_id,
            vec![
                (Layer::Invite, Offer::Absent),
                (Layer::Pkarr, Offer::Failed(reason.clone())),
                (Layer::Registry(reg_key), Offer::Delisted(reason.clone())),
            ],
            BASE_NOW,
        );
        prop_assert!(no_valid.is_err());

        let valid_pkarr = sign_announcement(
            &world_key,
            42,
            Visibility::Listed,
            BASE_NOW.saturating_add(3_600),
        )?;
        let with_valid = arbitrate(
            &world_id,
            vec![
                (Layer::Invite, Offer::Absent),
                (Layer::Pkarr, Offer::Announcement(valid_pkarr)),
                (Layer::Registry(reg_key), Offer::Delisted(reason.clone())),
            ],
            BASE_NOW,
        )
        .map_err(|err| TestCaseError::fail(format!("arbitrate failed: {err}")))?;

        prop_assert_eq!(with_valid.layer, Layer::Pkarr);
        prop_assert_eq!(&with_valid.considered[0], &(Layer::Invite, Outcome::Absent));
        prop_assert_eq!(&with_valid.considered[1], &(Layer::Pkarr, Outcome::Chosen));
        prop_assert_eq!(
            &with_valid.considered[2],
            &(Layer::Registry(reg_key), Outcome::Delisted(reason))
        );
    }
}
