//! Property-based tests for `id_sync::discovery_resolver` arbitration invariants (#4406, #25105).

use ed25519_dalek::SigningKey;
use id_sync::announcement::{
    Announcement, MAX_LIFETIME_SECONDS, Occupancy, SignedAnnouncement, Subject, Visibility,
};
use id_sync::discovery_resolver::{Layer, Offer, Outcome, arbitrate};
use proptest::prelude::*;

fn sign_world(
    world_seed: [u8; 32],
    node_id: [u8; 32],
    visibility: Visibility,
    issued_at: u64,
    expires_at: u64,
    seq: u64,
) -> Result<SignedAnnouncement, TestCaseError> {
    let key = SigningKey::from_bytes(&world_seed);
    let announcement = Announcement {
        world_id: key.verifying_key().to_bytes(),
        name: "harbor".to_owned(),
        description: "discovery resolver proptest world".to_owned(),
        subject: Subject::Endpoint {
            node_id,
            relay: None,
        },
        occupancy: Occupancy::HasRoom,
        tags: vec!["discovery".to_owned()],
        visibility,
        issued_at,
        expires_at,
        seq,
        facts_hash: None,
    };
    SignedAnnouncement::sign(&key, announcement)
        .map_err(|err| TestCaseError::fail(format!("failed to sign announcement: {err:#}")))
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn layer_order_and_display_contract(
        reg_a in any::<[u8; 32]>(),
        reg_b in any::<[u8; 32]>(),
    ) {
        prop_assert!(Layer::Invite < Layer::Pkarr);
        prop_assert!(Layer::Pkarr < Layer::Registry(reg_a));
        prop_assert_eq!(Layer::Registry(reg_a).cmp(&Layer::Registry(reg_b)), reg_a.cmp(&reg_b));

        prop_assert_eq!(Layer::Invite.to_string(), "invite link");
        prop_assert_eq!(Layer::Pkarr.to_string(), "pkarr");
        let expected_reg = format!(
            "registry {:02x}{:02x}{:02x}{:02x}",
            reg_a[0], reg_a[1], reg_a[2], reg_a[3]
        );
        prop_assert_eq!(Layer::Registry(reg_a).to_string(), expected_reg);
    }

    #[test]
    fn arbitrate_picks_highest_seq_regardless_of_input_order(
        world_seed in any::<[u8; 32]>(),
        node_id in any::<[u8; 32]>(),
        reg_key in any::<[u8; 32]>(),
        seq_invite in 1u64..=10_000,
        seq_pkarr in 1u64..=10_000,
        seq_reg in 1u64..=10_000,
        issued_at in 1_700_000_000u64..1_800_000_000,
        reverse_input in any::<bool>(),
    ) {
        prop_assume!(seq_invite != seq_pkarr && seq_pkarr != seq_reg && seq_invite != seq_reg);
        let expires_at = issued_at.saturating_add(3_600);
        let world_id = SigningKey::from_bytes(&world_seed)
            .verifying_key()
            .to_bytes();

        let ann_invite = sign_world(world_seed, node_id, Visibility::Listed, issued_at, expires_at, seq_invite)?;
        let ann_pkarr = sign_world(world_seed, node_id, Visibility::Listed, issued_at, expires_at, seq_pkarr)?;
        let ann_reg = sign_world(world_seed, node_id, Visibility::Listed, issued_at, expires_at, seq_reg)?;

        let mut offers = vec![
            (Layer::Registry(reg_key), Offer::Announcement(ann_reg)),
            (Layer::Invite, Offer::Announcement(ann_invite)),
            (Layer::Pkarr, Offer::Announcement(ann_pkarr)),
        ];
        if reverse_input {
            offers.reverse();
        }

        let Ok(resolution) = arbitrate(&world_id, offers, issued_at) else {
            return Err(TestCaseError::fail("expected arbitration to succeed"));
        };

        let max_seq = seq_invite.max(seq_pkarr).max(seq_reg);
        let expected_layer = if max_seq == seq_invite {
            Layer::Invite
        } else if max_seq == seq_pkarr {
            Layer::Pkarr
        } else {
            Layer::Registry(reg_key)
        };

        prop_assert_eq!(resolution.announcement.announcement.seq, max_seq);
        prop_assert_eq!(resolution.layer, expected_layer);
        prop_assert_eq!(resolution.considered.len(), 3);
        prop_assert_eq!(resolution.considered[0].0, Layer::Invite);
        prop_assert_eq!(resolution.considered[1].0, Layer::Pkarr);
        prop_assert_eq!(resolution.considered[2].0, Layer::Registry(reg_key));

        let chosen_count = resolution
            .considered
            .iter()
            .filter(|(_, outcome)| *outcome == Outcome::Chosen)
            .count();
        prop_assert_eq!(chosen_count, 1);

        for (layer, outcome) in &resolution.considered {
            if *layer == expected_layer {
                prop_assert_eq!(outcome, &Outcome::Chosen);
            } else {
                let expected_seq = match *layer {
                    Layer::Invite => seq_invite,
                    Layer::Pkarr => seq_pkarr,
                    Layer::Registry(_) => seq_reg,
                };
                prop_assert_eq!(outcome, &Outcome::Superseded { seq: expected_seq });
            }
        }
    }

    #[test]
    fn arbitrate_tie_breaks_by_layer_order(
        world_seed in any::<[u8; 32]>(),
        node_id in any::<[u8; 32]>(),
        reg_a in any::<[u8; 32]>(),
        reg_b in any::<[u8; 32]>(),
        seq in 1u64..=10_000,
        issued_at in 1_700_000_000u64..1_800_000_000,
    ) {
        prop_assume!(reg_a != reg_b);
        let (low_reg, high_reg) = if reg_a < reg_b { (reg_a, reg_b) } else { (reg_b, reg_a) };
        let expires_at = issued_at.saturating_add(3_600);
        let world_id = SigningKey::from_bytes(&world_seed)
            .verifying_key()
            .to_bytes();

        let ann = sign_world(world_seed, node_id, Visibility::Listed, issued_at, expires_at, seq)?;

        let Ok(res_all) = arbitrate(
            &world_id,
            vec![
                (Layer::Registry(high_reg), Offer::Announcement(ann.clone())),
                (Layer::Pkarr, Offer::Announcement(ann.clone())),
                (Layer::Invite, Offer::Announcement(ann.clone())),
            ],
            issued_at,
        ) else {
            return Err(TestCaseError::fail("expected tie-break across all layers to succeed"));
        };
        prop_assert_eq!(res_all.layer, Layer::Invite);

        let Ok(res_no_invite) = arbitrate(
            &world_id,
            vec![
                (Layer::Invite, Offer::Absent),
                (Layer::Registry(low_reg), Offer::Announcement(ann.clone())),
                (Layer::Pkarr, Offer::Announcement(ann.clone())),
            ],
            issued_at,
        ) else {
            return Err(TestCaseError::fail("expected pkarr tie-break to succeed"));
        };
        prop_assert_eq!(res_no_invite.layer, Layer::Pkarr);

        let Ok(res_regs) = arbitrate(
            &world_id,
            vec![
                (Layer::Registry(high_reg), Offer::Announcement(ann.clone())),
                (Layer::Registry(low_reg), Offer::Announcement(ann)),
            ],
            issued_at,
        ) else {
            return Err(TestCaseError::fail("expected registry tie-break to succeed"));
        };
        prop_assert_eq!(res_regs.layer, Layer::Registry(low_reg));
    }

    #[test]
    fn registry_unlisted_refused_while_direct_layers_accept(
        world_seed in any::<[u8; 32]>(),
        node_id in any::<[u8; 32]>(),
        reg_key in any::<[u8; 32]>(),
        seq_direct in 1u64..=10_000,
        seq_delta in 1u64..=10_000,
        issued_at in 1_700_000_000u64..1_800_000_000,
    ) {
        let expires_at = issued_at.saturating_add(3_600);
        let world_id = SigningKey::from_bytes(&world_seed)
            .verifying_key()
            .to_bytes();

        let direct_ann = sign_world(
            world_seed,
            node_id,
            Visibility::Unlisted,
            issued_at,
            expires_at,
            seq_direct,
        )?;
        let higher_reg_ann = sign_world(
            world_seed,
            node_id,
            Visibility::Unlisted,
            issued_at,
            expires_at,
            seq_direct.saturating_add(seq_delta),
        )?;

        let Ok(res) = arbitrate(
            &world_id,
            vec![
                (Layer::Pkarr, Offer::Announcement(direct_ann)),
                (Layer::Registry(reg_key), Offer::Announcement(higher_reg_ann.clone())),
            ],
            issued_at,
        ) else {
            return Err(TestCaseError::fail("expected pkarr unlisted world to win over refused registry"));
        };
        prop_assert_eq!(res.layer, Layer::Pkarr);
        prop_assert_eq!(res.announcement.announcement.seq, seq_direct);
        prop_assert!(matches!(res.considered[1].1, Outcome::Refused(_)));

        let reg_only = arbitrate(
            &world_id,
            vec![(Layer::Registry(reg_key), Offer::Announcement(higher_reg_ann))],
            issued_at,
        );
        prop_assert!(reg_only.is_err());
    }

    #[test]
    fn delisted_and_failed_layers_do_not_void_valid_announcement(
        world_seed in any::<[u8; 32]>(),
        node_id in any::<[u8; 32]>(),
        reg_a in any::<[u8; 32]>(),
        reg_b in any::<[u8; 32]>(),
        seq in 1u64..=10_000,
        issued_at in 1_700_000_000u64..1_800_000_000,
    ) {
        prop_assume!(reg_a != reg_b);
        let expires_at = issued_at.saturating_add(3_600);
        let world_id = SigningKey::from_bytes(&world_seed)
            .verifying_key()
            .to_bytes();

        let ann = sign_world(world_seed, node_id, Visibility::Listed, issued_at, expires_at, seq)?;
        let delisted_reason = "operator requested removal".to_owned();
        let failed_reason = "relay timeout".to_owned();

        let Ok(res) = arbitrate(
            &world_id,
            vec![
                (Layer::Registry(reg_a), Offer::Delisted(delisted_reason.clone())),
                (Layer::Registry(reg_b), Offer::Failed(failed_reason.clone())),
                (Layer::Pkarr, Offer::Announcement(ann)),
            ],
            issued_at,
        ) else {
            return Err(TestCaseError::fail("expected valid pkarr offer to survive delisted/failed registries"));
        };

        prop_assert_eq!(res.layer, Layer::Pkarr);
        prop_assert!(res
            .considered
            .iter()
            .any(|(l, o)| *l == Layer::Registry(reg_a) && *o == Outcome::Delisted(delisted_reason.clone())));
        prop_assert!(res
            .considered
            .iter()
            .any(|(l, o)| *l == Layer::Registry(reg_b) && *o == Outcome::Failed(failed_reason.clone())));
    }

    #[test]
    fn empty_wrong_world_and_expired_offers_fail(
        world_seed in any::<[u8; 32]>(),
        other_seed in any::<[u8; 32]>(),
        node_id in any::<[u8; 32]>(),
        issued_at in 1_700_000_000u64..1_800_000_000,
        lifetime in 1u64..=MAX_LIFETIME_SECONDS,
        extra in 0u64..=10_000,
    ) {
        prop_assume!(world_seed != other_seed);
        let expires_at = issued_at.saturating_add(lifetime);
        let world_id = SigningKey::from_bytes(&world_seed)
            .verifying_key()
            .to_bytes();

        prop_assert!(arbitrate(&world_id, Vec::new(), issued_at).is_err());

        let wrong_world_ann = sign_world(other_seed, node_id, Visibility::Listed, issued_at, expires_at, 1)?;
        prop_assert!(arbitrate(
            &world_id,
            vec![(Layer::Invite, Offer::Announcement(wrong_world_ann))],
            issued_at,
        )
        .is_err());

        let expired_ann = sign_world(world_seed, node_id, Visibility::Listed, issued_at, expires_at, 2)?;
        prop_assert!(arbitrate(
            &world_id,
            vec![(Layer::Pkarr, Offer::Announcement(expired_ann))],
            expires_at.saturating_add(extra),
        )
        .is_err());
    }
}
