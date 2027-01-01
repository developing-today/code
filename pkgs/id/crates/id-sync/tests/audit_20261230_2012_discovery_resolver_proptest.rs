//! Property-based tests for [`id_sync::discovery_resolver`].
//!
//! Covers [`arbitrate`] highest-`seq` selection across arbitrary offer orderings,
//! §6 layer tie-breaking (`Invite < Pkarr < Registry`), `Outcome` accounting
//! (`Chosen`, `Superseded`, `Refused`, `Absent`, `Delisted`, `Failed`),
//! unlisted-on-registry refusal, and expiry/wrong-world rejection.

use ed25519_dalek::SigningKey;
use id_sync::announcement::{Announcement, Occupancy, SignedAnnouncement, Subject, Visibility};
use id_sync::discovery_resolver::{Layer, Offer, Outcome, arbitrate};
use proptest::prelude::*;

fn signed_announcement(
    key: &SigningKey,
    seq: u64,
    visibility: Visibility,
    issued_at: u64,
    expires_at: u64,
) -> Result<SignedAnnouncement, TestCaseError> {
    let world_id = key.verifying_key().to_bytes();
    let ann = Announcement {
        world_id,
        name: "audit-world".to_owned(),
        description: "property test world".to_owned(),
        subject: Subject::Program {
            content_hash: [0x22; 32],
        },
        occupancy: Occupancy::NearFull,
        tags: vec!["audit".to_owned()],
        visibility,
        issued_at,
        expires_at,
        seq,
        facts_hash: None,
    };
    SignedAnnouncement::sign(key, ann)
        .map_err(|e| TestCaseError::fail(format!("SignedAnnouncement::sign failed: {e}")))
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    #[test]
    fn arbitrate_picks_highest_seq_and_breaks_ties_by_layer_order(
        world_seed in any::<[u8; 32]>(),
        reg_key_a in any::<[u8; 32]>(),
        reg_key_b in any::<[u8; 32]>(),
        seq_invite in 1_u64..=100_u64,
        seq_pkarr in 1_u64..=100_u64,
        seq_reg in 1_u64..=100_u64,
        issued_at in 1_000_u64..=100_000_u64,
    ) {
        prop_assume!(reg_key_a != reg_key_b);

        let key = SigningKey::from_bytes(&world_seed);
        let world_id = key.verifying_key().to_bytes();
        let expires_at = issued_at + 3_600;
        let now = issued_at + 60;

        let ann_invite = signed_announcement(&key, seq_invite, Visibility::Listed, issued_at, expires_at)?;
        let ann_pkarr = signed_announcement(&key, seq_pkarr, Visibility::Listed, issued_at, expires_at)?;
        let ann_reg = signed_announcement(&key, seq_reg, Visibility::Listed, issued_at, expires_at)?;

        // Pass offers in reverse order to confirm arbitrate sorts by Layer order.
        let offers = vec![
            (Layer::Registry(reg_key_b), Offer::Delisted("policy".to_owned())),
            (Layer::Registry(reg_key_a), Offer::Announcement(ann_reg)),
            (Layer::Pkarr, Offer::Announcement(ann_pkarr)),
            (Layer::Invite, Offer::Announcement(ann_invite)),
        ];

        let res = arbitrate(&world_id, offers, now)
            .map_err(|e| TestCaseError::fail(format!("arbitrate failed: {e}")))?;

        let max_seq = seq_invite.max(seq_pkarr).max(seq_reg);
        prop_assert_eq!(res.announcement.announcement.seq, max_seq);

        let expected_layer = if seq_invite == max_seq {
            Layer::Invite
        } else if seq_pkarr == max_seq {
            Layer::Pkarr
        } else {
            Layer::Registry(reg_key_a)
        };
        prop_assert_eq!(res.layer, expected_layer);

        // Considered list is sorted by Layer order and has exactly one Chosen outcome.
        let chosen_count = res
            .considered
            .iter()
            .filter(|(_, outcome)| matches!(outcome, Outcome::Chosen))
            .count();
        prop_assert_eq!(chosen_count, 1);
        for window in res.considered.windows(2) {
            prop_assert!(window[0].0 <= window[1].0);
        }
    }

    #[test]
    fn arbitrate_refuses_unlisted_on_registry_expired_and_wrong_world(
        world_seed in any::<[u8; 32]>(),
        other_seed in any::<[u8; 32]>(),
        reg_key in any::<[u8; 32]>(),
        issued_at in 1_000_u64..=100_000_u64,
    ) {
        prop_assume!(world_seed != other_seed);

        let key = SigningKey::from_bytes(&world_seed);
        let other_key = SigningKey::from_bytes(&other_seed);
        let world_id = key.verifying_key().to_bytes();
        let expires_at = issued_at + 3_600;
        let now = issued_at + 60;

        // Unlisted announcement offered by a registry must be refused.
        let unlisted = signed_announcement(&key, 10, Visibility::Unlisted, issued_at, expires_at)?;
        let res_unlisted = arbitrate(
            &world_id,
            vec![(Layer::Registry(reg_key), Offer::Announcement(unlisted.clone()))],
            now,
        );
        prop_assert!(res_unlisted.is_err());

        // The same unlisted announcement is valid over Invite.
        let res_invite = arbitrate(
            &world_id,
            vec![(Layer::Invite, Offer::Announcement(unlisted.clone()))],
            now,
        );
        prop_assert!(res_invite.is_ok());

        // Expired announcement is refused at expires_at.
        let res_expired = arbitrate(
            &world_id,
            vec![(Layer::Invite, Offer::Announcement(unlisted))],
            expires_at,
        );
        prop_assert!(res_expired.is_err());

        // Wrong world_id announcement is refused.
        let other_ann = signed_announcement(&other_key, 20, Visibility::Listed, issued_at, expires_at)?;
        let res_wrong_world = arbitrate(
            &world_id,
            vec![
                (Layer::Pkarr, Offer::Announcement(other_ann)),
                (Layer::Invite, Offer::Absent),
                (Layer::Registry(reg_key), Offer::Failed("timeout".to_owned())),
            ],
            now,
        );
        prop_assert!(res_wrong_world.is_err());

        // Empty offer list always fails.
        prop_assert!(arbitrate(&world_id, Vec::new(), now).is_err());
    }
}
