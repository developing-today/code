//! Property-based tests for `id_sync::discovery_resolver` (`Crate Audit 1A`, `Refs #4406`, `Refs #25105`).
//!
//! Covers pure `arbitrate` invariants: highest valid `seq` wins regardless of
//! layer or input order, equal-`seq` ties break strictly by §6 layer order
//! (`Invite < Pkarr < Registry(key)`), expired / wrong-world / unlisted-registry
//! offers are refused without blocking valid offers, `Delisted`/`Absent`/`Failed`
//! outcomes are preserved in `considered`, and arbitration fails when no valid
//! offer is present.

use ed25519_dalek::SigningKey;
use id_sync::announcement::{Announcement, Occupancy, SignedAnnouncement, Subject, Visibility};
use id_sync::discovery_resolver::{Layer, Offer, Outcome, arbitrate};
use proptest::prelude::*;

fn make_signed(
    key: &SigningKey,
    seq: u64,
    issued_at: u64,
    lifetime: u64,
    visibility: Visibility,
) -> Result<SignedAnnouncement, String> {
    let world_id = key.verifying_key().to_bytes();
    let ann = Announcement {
        world_id,
        name: format!("world-{seq}"),
        description: "proptest announcement".to_owned(),
        subject: Subject::Program {
            content_hash: [0xAB_u8; 32],
        },
        occupancy: Occupancy::HasRoom,
        tags: vec!["audit".to_owned()],
        visibility,
        issued_at,
        expires_at: issued_at.saturating_add(lifetime),
        seq,
        facts_hash: None,
    };
    SignedAnnouncement::sign(key, ann).map_err(|err| err.to_string())
}

proptest! {
    #[test]
    fn arbitrate_picks_highest_seq_regardless_of_layer_and_sorts_considered(
        seed in any::<[u8; 32]>(),
        reg_key in any::<[u8; 32]>(),
        seq_invite in 1_u64..=1_000_u64,
        seq_pkarr in 1_u64..=1_000_u64,
        seq_reg in 1_u64..=1_000_u64,
        now in 1_000_u64..=10_000_u64,
        reverse_input in any::<bool>(),
    ) {
        prop_assume!(seq_invite != seq_pkarr && seq_pkarr != seq_reg && seq_invite != seq_reg);

        let key = SigningKey::from_bytes(&seed);
        let world_id = key.verifying_key().to_bytes();

        let ann_invite = match make_signed(&key, seq_invite, now, 3_600, Visibility::Listed) {
            Ok(a) => a,
            Err(err) => return Err(TestCaseError::fail(err)),
        };
        let ann_pkarr = match make_signed(&key, seq_pkarr, now, 3_600, Visibility::Listed) {
            Ok(a) => a,
            Err(err) => return Err(TestCaseError::fail(err)),
        };
        let ann_reg = match make_signed(&key, seq_reg, now, 3_600, Visibility::Listed) {
            Ok(a) => a,
            Err(err) => return Err(TestCaseError::fail(err)),
        };

        let mut offers = vec![
            (Layer::Registry(reg_key), Offer::Announcement(ann_reg)),
            (Layer::Invite, Offer::Announcement(ann_invite)),
            (Layer::Pkarr, Offer::Announcement(ann_pkarr)),
        ];
        if reverse_input {
            offers.reverse();
        }

        let res = match arbitrate(&world_id, offers, now) {
            Ok(r) => r,
            Err(err) => return Err(TestCaseError::fail(format!("arbitrate failed: {err}"))),
        };

        let max_seq = seq_invite.max(seq_pkarr).max(seq_reg);
        prop_assert_eq!(res.announcement.announcement.seq, max_seq);

        let expected_layer = if max_seq == seq_invite {
            Layer::Invite
        } else if max_seq == seq_pkarr {
            Layer::Pkarr
        } else {
            Layer::Registry(reg_key)
        };
        prop_assert_eq!(res.layer, expected_layer);

        // `considered` is always in strict §6 Layer order.
        let layers: Vec<Layer> = res.considered.iter().map(|(l, _)| *l).collect();
        prop_assert_eq!(layers, vec![Layer::Invite, Layer::Pkarr, Layer::Registry(reg_key)]);

        let chosen_count = res
            .considered
            .iter()
            .filter(|(_, outcome)| *outcome == Outcome::Chosen)
            .count();
        let superseded_count = res
            .considered
            .iter()
            .filter(|(_, outcome)| matches!(outcome, Outcome::Superseded { .. }))
            .count();
        prop_assert_eq!(chosen_count, 1);
        prop_assert_eq!(superseded_count, 2);
    }

    #[test]
    fn arbitrate_breaks_equal_seq_ties_by_layer_order(
        seed in any::<[u8; 32]>(),
        reg_key_a in any::<[u8; 32]>(),
        reg_key_b in any::<[u8; 32]>(),
        seq in 1_u64..=10_000_u64,
        now in 1_000_u64..=10_000_u64,
    ) {
        let key = SigningKey::from_bytes(&seed);
        let world_id = key.verifying_key().to_bytes();

        let ann = match make_signed(&key, seq, now, 3_600, Visibility::Listed) {
            Ok(a) => a,
            Err(err) => return Err(TestCaseError::fail(err)),
        };

        // Invite beats Pkarr and Registry on equal seq.
        let res_all = match arbitrate(
            &world_id,
            vec![
                (Layer::Registry(reg_key_a), Offer::Announcement(ann.clone())),
                (Layer::Pkarr, Offer::Announcement(ann.clone())),
                (Layer::Invite, Offer::Announcement(ann.clone())),
            ],
            now,
        ) {
            Ok(r) => r,
            Err(err) => return Err(TestCaseError::fail(format!("arbitrate failed: {err}"))),
        };
        prop_assert_eq!(res_all.layer, Layer::Invite);

        // Pkarr beats Registry on equal seq when Invite is absent.
        let res_no_invite = match arbitrate(
            &world_id,
            vec![
                (Layer::Registry(reg_key_b), Offer::Announcement(ann.clone())),
                (Layer::Pkarr, Offer::Announcement(ann)),
                (Layer::Invite, Offer::Absent),
            ],
            now,
        ) {
            Ok(r) => r,
            Err(err) => return Err(TestCaseError::fail(format!("arbitrate failed: {err}"))),
        };
        prop_assert_eq!(res_no_invite.layer, Layer::Pkarr);
    }

    #[test]
    fn arbitrate_refuses_unlisted_registry_expired_and_wrong_world_without_blocking_valid(
        seed in any::<[u8; 32]>(),
        other_seed in any::<[u8; 32]>(),
        reg_unlisted in any::<[u8; 32]>(),
        reg_delisted in any::<[u8; 32]>(),
        seq_valid in 1_u64..=500_u64,
        now in 5_000_u64..=50_000_u64,
    ) {
        let key = SigningKey::from_bytes(&seed);
        let other_key = SigningKey::from_bytes(&other_seed);
        prop_assume!(key.verifying_key().to_bytes() != other_key.verifying_key().to_bytes());
        prop_assume!(reg_unlisted != reg_delisted);

        let world_id = key.verifying_key().to_bytes();

        // Valid Unlisted announcement on Invite (allowed on Invite/Pkarr, higher seq on Registry is Unlisted -> refused).
        let valid_invite = match make_signed(&key, seq_valid, now, 3_600, Visibility::Unlisted) {
            Ok(a) => a,
            Err(err) => return Err(TestCaseError::fail(err)),
        };
        let unlisted_from_registry = match make_signed(&key, seq_valid + 100, now, 3_600, Visibility::Unlisted) {
            Ok(a) => a,
            Err(err) => return Err(TestCaseError::fail(err)),
        };
        let wrong_world_pkarr = match make_signed(&other_key, seq_valid + 200, now, 3_600, Visibility::Listed) {
            Ok(a) => a,
            Err(err) => return Err(TestCaseError::fail(err)),
        };

        let res = match arbitrate(
            &world_id,
            vec![
                (Layer::Registry(reg_unlisted), Offer::Announcement(unlisted_from_registry)),
                (Layer::Registry(reg_delisted), Offer::Delisted("spam".to_owned())),
                (Layer::Pkarr, Offer::Announcement(wrong_world_pkarr)),
                (Layer::Invite, Offer::Announcement(valid_invite)),
            ],
            now,
        ) {
            Ok(r) => r,
            Err(err) => return Err(TestCaseError::fail(format!("arbitrate failed: {err}"))),
        };

        prop_assert_eq!(res.layer, Layer::Invite);
        prop_assert_eq!(res.announcement.announcement.seq, seq_valid);
        prop_assert!(res.considered.iter().any(|(l, o)| *l == Layer::Pkarr && matches!(o, Outcome::Refused(_))));
        prop_assert!(res.considered.iter().any(|(l, o)| *l == Layer::Registry(reg_unlisted) && matches!(o, Outcome::Refused(_))));
        prop_assert!(res.considered.iter().any(|(l, o)| *l == Layer::Registry(reg_delisted) && *o == Outcome::Delisted("spam".to_owned())));
    }

    #[test]
    fn arbitrate_fails_when_only_expired_or_non_announcement_offers(
        seed in any::<[u8; 32]>(),
        reg_key in any::<[u8; 32]>(),
        seq in 1_u64..=1_000_u64,
        issued_at in 1_000_u64..=10_000_u64,
        lifetime in 1_u64..=3_600_u64,
    ) {
        let key = SigningKey::from_bytes(&seed);
        let world_id = key.verifying_key().to_bytes();
        let expired_now = issued_at.saturating_add(lifetime);

        let expired_ann = match make_signed(&key, seq, issued_at, lifetime, Visibility::Listed) {
            Ok(a) => a,
            Err(err) => return Err(TestCaseError::fail(err)),
        };

        prop_assert!(arbitrate(&world_id, Vec::new(), expired_now).is_err());
        prop_assert!(
            arbitrate(
                &world_id,
                vec![
                    (Layer::Invite, Offer::Announcement(expired_ann)),
                    (Layer::Pkarr, Offer::Failed("timeout".to_owned())),
                    (Layer::Registry(reg_key), Offer::Absent),
                ],
                expired_now,
            )
            .is_err()
        );
    }
}
