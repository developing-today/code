//! Property-based tests for `id_sync::discovery_resolver::arbitrate`:
//! highest-seq precedence, §6 layer tie-breaking, visibility enforcement,
//! expiry/world-id rejection, and tombstone isolation.

use ed25519_dalek::SigningKey;
use id_sync::announcement::{
    Announcement, MAX_LIFETIME_SECONDS, Occupancy, SignedAnnouncement, Subject, Visibility,
};
use id_sync::discovery_resolver::{Layer, Offer, Outcome, arbitrate};
use proptest::prelude::*;

fn make_signed(
    key_seed: [u8; 32],
    seq: u64,
    issued_at: u64,
    lifetime: u64,
    visibility: Visibility,
) -> Result<([u8; 32], SignedAnnouncement), TestCaseError> {
    let key = SigningKey::from_bytes(&key_seed);
    let world_id = key.verifying_key().to_bytes();
    let bounded_lifetime = lifetime.clamp(1, MAX_LIFETIME_SECONDS);
    let expires_at = issued_at.saturating_add(bounded_lifetime);
    let announcement = Announcement {
        world_id,
        name: format!("world-{seq}"),
        description: "proptest world".to_owned(),
        subject: Subject::Endpoint {
            node_id: world_id,
            relay: None,
        },
        occupancy: Occupancy::HasRoom,
        tags: vec!["audit".to_owned()],
        visibility,
        issued_at,
        expires_at,
        seq,
        facts_hash: None,
    };
    match SignedAnnouncement::sign(&key, announcement) {
        Ok(signed) => Ok((world_id, signed)),
        Err(err) => Err(TestCaseError::fail(format!("sign failed: {err:#}"))),
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn arbitrate_highest_seq_wins_regardless_of_layer_order(
        key_seed in any::<[u8; 32]>(),
        reg_key in any::<[u8; 32]>(),
        base_seq in 1u64..100_000,
        d1 in 1u64..1_000,
        d2 in 1u64..1_000,
        reverse_input in any::<bool>(),
    ) {
        let issued_at = 1_700_000_000u64;
        let now = issued_at + 60;
        let seq_low = base_seq;
        let seq_mid = base_seq + d1;
        let seq_high = seq_mid + d2;

        let (world_id, ann_low) = make_signed(key_seed, seq_low, issued_at, 3_600, Visibility::Listed)?;
        let (_, ann_mid) = make_signed(key_seed, seq_mid, issued_at, 3_600, Visibility::Listed)?;
        let (_, ann_high) = make_signed(key_seed, seq_high, issued_at, 3_600, Visibility::Listed)?;

        let mut offers = vec![
            (Layer::Invite, Offer::Announcement(ann_low)),
            (Layer::Pkarr, Offer::Announcement(ann_mid)),
            (Layer::Registry(reg_key), Offer::Announcement(ann_high)),
        ];
        if reverse_input {
            offers.reverse();
        }

        let res = match arbitrate(&world_id, offers, now) {
            Ok(r) => r,
            Err(err) => return Err(TestCaseError::fail(format!("arbitrate failed: {err:#}"))),
        };
        prop_assert_eq!(res.layer, Layer::Registry(reg_key));
        prop_assert_eq!(res.announcement.announcement.seq, seq_high);
        prop_assert_eq!(res.considered.len(), 3);
        prop_assert_eq!(res.considered[0].clone(), (Layer::Invite, Outcome::Superseded { seq: seq_low }));
        prop_assert_eq!(res.considered[1].clone(), (Layer::Pkarr, Outcome::Superseded { seq: seq_mid }));
        prop_assert_eq!(res.considered[2].clone(), (Layer::Registry(reg_key), Outcome::Chosen));
    }

    #[test]
    fn arbitrate_equal_seq_tie_breaks_by_section_6_layer_order(
        key_seed in any::<[u8; 32]>(),
        reg_a in any::<[u8; 32]>(),
        reg_b in any::<[u8; 32]>(),
        seq in 1u64..100_000,
    ) {
        prop_assume!(reg_a != reg_b);
        let issued_at = 1_700_000_000u64;
        let now = issued_at + 10;
        let (world_id, ann) = make_signed(key_seed, seq, issued_at, 3_600, Visibility::Listed)?;

        // Invite beats Pkarr and Registry on equal seq.
        let offers_all = vec![
            (Layer::Registry(reg_b), Offer::Announcement(ann.clone())),
            (Layer::Pkarr, Offer::Announcement(ann.clone())),
            (Layer::Invite, Offer::Announcement(ann.clone())),
            (Layer::Registry(reg_a), Offer::Announcement(ann.clone())),
        ];
        let res_all = match arbitrate(&world_id, offers_all, now) {
            Ok(r) => r,
            Err(err) => return Err(TestCaseError::fail(format!("arbitrate failed: {err:#}"))),
        };
        prop_assert_eq!(res_all.layer, Layer::Invite);
        prop_assert_eq!(res_all.considered[0].clone(), (Layer::Invite, Outcome::Chosen));

        // Among registries alone, lower key wins equal-seq tie.
        let min_reg = if reg_a < reg_b { reg_a } else { reg_b };
        let offers_regs = vec![
            (Layer::Registry(reg_b), Offer::Announcement(ann.clone())),
            (Layer::Registry(reg_a), Offer::Announcement(ann)),
        ];
        let res_regs = match arbitrate(&world_id, offers_regs, now) {
            Ok(r) => r,
            Err(err) => return Err(TestCaseError::fail(format!("arbitrate failed: {err:#}"))),
        };
        prop_assert_eq!(res_regs.layer, Layer::Registry(min_reg));
    }

    #[test]
    fn arbitrate_refuses_unlisted_from_registry_but_accepts_direct_layers(
        key_seed in any::<[u8; 32]>(),
        reg_key in any::<[u8; 32]>(),
        seq_direct in 1u64..10_000,
        seq_reg_delta in 1u64..10_000,
        use_invite in any::<bool>(),
    ) {
        let issued_at = 1_700_000_000u64;
        let now = issued_at + 10;
        let (world_id, direct_ann) =
            make_signed(key_seed, seq_direct, issued_at, 3_600, Visibility::Unlisted)?;
        let (_, higher_unlisted) = make_signed(
            key_seed,
            seq_direct + seq_reg_delta,
            issued_at,
            3_600,
            Visibility::Unlisted,
        )?;

        // Registry-only unlisted offer must be refused and cause arbitration error.
        let reg_only = arbitrate(
            &world_id,
            vec![(Layer::Registry(reg_key), Offer::Announcement(higher_unlisted.clone()))],
            now,
        );
        prop_assert!(reg_only.is_err());

        // Direct layer (Invite or Pkarr) accepts the unlisted world even when a registry offers a higher seq.
        let direct_layer = if use_invite { Layer::Invite } else { Layer::Pkarr };
        let res = match arbitrate(
            &world_id,
            vec![
                (Layer::Registry(reg_key), Offer::Announcement(higher_unlisted)),
                (direct_layer, Offer::Announcement(direct_ann)),
            ],
            now,
        ) {
            Ok(r) => r,
            Err(err) => return Err(TestCaseError::fail(format!("arbitrate failed: {err:#}"))),
        };
        prop_assert_eq!(res.layer, direct_layer);
        prop_assert_eq!(res.announcement.announcement.seq, seq_direct);
        prop_assert!(matches!(res.considered[1].1, Outcome::Refused(_)));
    }

    #[test]
    fn arbitrate_rejects_expired_and_wrong_world_id(
        key_seed in any::<[u8; 32]>(),
        other_seed in any::<[u8; 32]>(),
        lifetime in 1u64..3_600,
        past_expiry in 0u64..3_600,
    ) {
        prop_assume!(key_seed != other_seed);
        let issued_at = 1_700_000_000u64;
        let (world_id, signed) =
            make_signed(key_seed, 10, issued_at, lifetime, Visibility::Listed)?;
        let (other_world_id, other_signed) =
            make_signed(other_seed, 99, issued_at, lifetime, Visibility::Listed)?;
        prop_assume!(world_id != other_world_id);

        // At or after expires_at, announcement is void.
        let expired_now = signed.announcement.expires_at.saturating_add(past_expiry);
        let expired_res = arbitrate(
            &world_id,
            vec![(Layer::Invite, Offer::Announcement(signed.clone()))],
            expired_now,
        );
        prop_assert!(expired_res.is_err());

        // Valid announcement for a different world_id is refused.
        let wrong_world_res = arbitrate(
            &world_id,
            vec![(Layer::Pkarr, Offer::Announcement(other_signed))],
            issued_at + 1,
        );
        prop_assert!(wrong_world_res.is_err());
    }

    #[test]
    fn arbitrate_delisted_or_failed_layers_never_void_valid_offer(
        key_seed in any::<[u8; 32]>(),
        reg_delist in any::<[u8; 32]>(),
        reg_fail in any::<[u8; 32]>(),
        reason in "[a-z ]{1,24}",
        seq in 1u64..100_000,
    ) {
        prop_assume!(reg_delist != reg_fail);
        let issued_at = 1_700_000_000u64;
        let now = issued_at + 1;
        let (world_id, signed) = make_signed(key_seed, seq, issued_at, 3_600, Visibility::Listed)?;

        let res = match arbitrate(
            &world_id,
            vec![
                (Layer::Invite, Offer::Absent),
                (Layer::Pkarr, Offer::Announcement(signed)),
                (Layer::Registry(reg_delist), Offer::Delisted(reason.clone())),
                (Layer::Registry(reg_fail), Offer::Failed(reason.clone())),
            ],
            now,
        ) {
            Ok(r) => r,
            Err(err) => return Err(TestCaseError::fail(format!("arbitrate failed: {err:#}"))),
        };
        prop_assert_eq!(res.layer, Layer::Pkarr);
        prop_assert_eq!(res.announcement.announcement.seq, seq);
        prop_assert!(res.considered.contains(&(Layer::Invite, Outcome::Absent)));
        prop_assert!(res.considered.contains(&(Layer::Registry(reg_delist), Outcome::Delisted(reason.clone()))));
        prop_assert!(res.considered.contains(&(Layer::Registry(reg_fail), Outcome::Failed(reason))));
    }
}

#[test]
fn arbitrate_empty_or_non_valid_offers_fail() {
    let world_id = [0x42u8; 32];
    assert!(arbitrate(&world_id, Vec::new(), 1_700_000_000).is_err());
    assert!(
        arbitrate(
            &world_id,
            vec![
                (Layer::Invite, Offer::Absent),
                (Layer::Pkarr, Offer::Failed("timeout".to_owned())),
                (
                    Layer::Registry([1u8; 32]),
                    Offer::Delisted("spam".to_owned())
                ),
            ],
            1_700_000_000,
        )
        .is_err()
    );
}
