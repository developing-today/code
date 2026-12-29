//! Property-based tests for `discovery_resolver::arbitrate` ordering, tie-breaking, and refusal rules.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ed25519_dalek::SigningKey;
use id_sync::announcement::{Announcement, Occupancy, SignedAnnouncement, Subject, Visibility};
use id_sync::discovery_resolver::{Layer, Offer, Outcome, arbitrate};
use proptest::prelude::*;

fn signed_announcement(
    key: &SigningKey,
    seq: u64,
    issued_at: u64,
    expires_at: u64,
    visibility: Visibility,
) -> SignedAnnouncement {
    let world_id = key.verifying_key().to_bytes();
    let ann = Announcement {
        world_id,
        name: "audit-world".to_owned(),
        description: "property test world".to_owned(),
        subject: Subject::Endpoint {
            node_id: world_id,
            relay: None,
        },
        occupancy: Occupancy::HasRoom,
        tags: vec!["sync".to_owned()],
        visibility,
        issued_at,
        expires_at,
        seq,
        facts_hash: None,
    };
    SignedAnnouncement::sign(key, ann).expect("valid announcement signs")
}

proptest! {
    #[test]
    fn layer_ordering_matches_spec_and_display_is_non_empty(
        k1 in any::<[u8; 32]>(),
        k2 in any::<[u8; 32]>(),
    ) {
        prop_assert!(Layer::Invite < Layer::Pkarr);
        prop_assert!(Layer::Pkarr < Layer::Registry(k1));
        prop_assert_eq!(Layer::Registry(k1).cmp(&Layer::Registry(k2)), k1.cmp(&k2));

        prop_assert_eq!(Layer::Invite.to_string(), "invite link");
        prop_assert_eq!(Layer::Pkarr.to_string(), "pkarr");
        let reg_str = Layer::Registry(k1).to_string();
        prop_assert!(reg_str.starts_with("registry "));
        prop_assert_eq!(reg_str.len(), "registry ".len() + 8);
    }

    #[test]
    fn arbitrate_picks_highest_seq_and_breaks_ties_by_layer_order(
        seed in any::<[u8; 32]>(),
        reg_key in any::<[u8; 32]>(),
        seq_invite in 1_u64..1000,
        seq_pkarr in 1_u64..1000,
        seq_reg in 1_u64..1000,
    ) {
        let key = SigningKey::from_bytes(&seed);
        let world_id = key.verifying_key().to_bytes();
        let now = 2_000_u64;

        let a_invite = signed_announcement(&key, seq_invite, 1_000, 10_000, Visibility::Listed);
        let a_pkarr = signed_announcement(&key, seq_pkarr, 1_000, 10_000, Visibility::Listed);
        let a_reg = signed_announcement(&key, seq_reg, 1_000, 10_000, Visibility::Listed);

        // Pass in reverse layer order to prove arbitrate sorts by Layer first.
        let offers = vec![
            (Layer::Registry(reg_key), Offer::Announcement(a_reg)),
            (Layer::Pkarr, Offer::Announcement(a_pkarr)),
            (Layer::Invite, Offer::Announcement(a_invite)),
        ];

        let res = arbitrate(&world_id, offers, now).expect("valid offers resolve");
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
        prop_assert_eq!(res.considered.len(), 3);
        prop_assert_eq!(res.considered[0].0, Layer::Invite);
        prop_assert_eq!(res.considered[1].0, Layer::Pkarr);
        prop_assert_eq!(res.considered[2].0, Layer::Registry(reg_key));
    }

    #[test]
    fn arbitrate_refuses_unlisted_from_registry_expired_and_wrong_world(
        seed_a in any::<[u8; 32]>(),
        seed_b in any::<[u8; 32]>(),
        reg_key in any::<[u8; 32]>(),
        seq in 1_u64..1000,
    ) {
        prop_assume!(seed_a != seed_b);
        let key_a = SigningKey::from_bytes(&seed_a);
        let key_b = SigningKey::from_bytes(&seed_b);
        let world_a = key_a.verifying_key().to_bytes();

        let unlisted = signed_announcement(&key_a, seq, 1_000, 10_000, Visibility::Unlisted);
        let expired = signed_announcement(&key_a, seq + 1, 1_000, 2_000, Visibility::Listed);
        let other_world = signed_announcement(&key_b, seq + 2, 1_000, 10_000, Visibility::Listed);

        let all_bad = vec![
            (Layer::Registry(reg_key), Offer::Announcement(unlisted.clone())),
            (Layer::Pkarr, Offer::Announcement(expired)),
            (Layer::Invite, Offer::Announcement(other_world)),
        ];
        prop_assert!(arbitrate(&world_a, all_bad, 2_000).is_err());

        // Same unlisted announcement is accepted over Invite.
        let via_invite = vec![
            (Layer::Registry(reg_key), Offer::Announcement(unlisted.clone())),
            (Layer::Invite, Offer::Announcement(unlisted)),
        ];
        let res = arbitrate(&world_a, via_invite, 2_000).expect("invite accepts unlisted");
        prop_assert_eq!(res.layer, Layer::Invite);
        prop_assert!(matches!(res.considered[0].1, Outcome::Chosen));
        prop_assert!(matches!(res.considered[1].1, Outcome::Refused(_)));
    }
}

#[test]
fn arbitrate_empty_and_non_announcement_offers_fail_with_reasons() {
    let world_id = [9_u8; 32];
    let empty_err = arbitrate(&world_id, Vec::new(), 1_000).unwrap_err();
    assert!(
        empty_err
            .to_string()
            .contains("no discovery layer was asked")
    );

    let non_valid = vec![
        (
            Layer::Registry([1_u8; 32]),
            Offer::Delisted("policy".to_owned()),
        ),
        (Layer::Pkarr, Offer::Failed("timeout".to_owned())),
        (Layer::Invite, Offer::Absent),
    ];
    let err = arbitrate(&world_id, non_valid, 1_000).unwrap_err();
    let msg = err.to_string();
    assert!(msg.contains("invite link"));
    assert!(msg.contains("pkarr"));
    assert!(msg.contains("delisted: policy"));
}
