#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! Property-based tests for `id_sync::discovery_join` and
//! `id_sync::discovery_resolver` (Crate Audit 1A `id-sync`).

use ed25519_dalek::SigningKey;
use id_sync::announcement::{Announcement, Occupancy, SignedAnnouncement, Subject, Visibility};
use id_sync::discovery_client::{ClientDiscoveryConfig, RELAY_REQUIRED_DISCLOSURE};
use id_sync::discovery_join::{
    DIRECT_DISCLOSURE, FACTS_ABSENT_DISCLOSURE, FactsState, JoinRoute, facts_state, route_for,
};
use id_sync::discovery_resolver::{Layer, Offer, Outcome, arbitrate};
use proptest::prelude::*;

fn sign_announcement(
    key: &SigningKey,
    world_id: [u8; 32],
    seq: u64,
    visibility: Visibility,
    issued_at: u64,
    expires_at: u64,
) -> SignedAnnouncement {
    SignedAnnouncement::sign(
        key,
        Announcement {
            world_id,
            name: "AuditWorld".to_owned(),
            description: "proptest world".to_owned(),
            subject: Subject::Endpoint {
                node_id: [0x22; 32],
                relay: Some("https://relay.example".to_owned()),
            },
            occupancy: Occupancy::HasRoom,
            tags: Vec::new(),
            visibility,
            issued_at,
            expires_at,
            seq,
            facts_hash: None,
        },
    )
    .unwrap()
}

proptest! {
    /// `route_for` enforces `relay_required`: refuses `None` relay when required,
    /// emits `RelayOnly` with `RELAY_REQUIRED_DISCLOSURE` when a relay is present,
    /// and emits `DirectAllowed` with `DIRECT_DISCLOSURE` when direct is allowed.
    #[test]
    fn route_for_enforces_relay_required_and_disclosures(
        relay_required in any::<bool>(),
        relay in prop::option::of("https://[a-z]{3,10}\\.example"),
    ) {
        let cfg = ClientDiscoveryConfig {
            subscribed_registries: Vec::new(),
            relay_required,
            facts_required: false,
        };
        let res = route_for(&cfg, relay.as_deref());
        match (relay_required, relay) {
            (true, None) => prop_assert!(res.is_err()),
            (true, Some(r)) => {
                let route = res.unwrap();
                prop_assert_eq!(route.clone(), JoinRoute::RelayOnly { relay: r });
                prop_assert!(!route.opens_direct());
                prop_assert_eq!(route.disclosure(), RELAY_REQUIRED_DISCLOSURE);
            }
            (false, r) => {
                let route = res.unwrap();
                prop_assert_eq!(route.clone(), JoinRoute::DirectAllowed { relay: r });
                prop_assert!(route.opens_direct());
                prop_assert_eq!(route.disclosure(), DIRECT_DISCLOSURE);
            }
        }
    }

    /// `facts_state` returns `FactsState::Absent` with `FACTS_ABSENT_DISCLOSURE`
    /// whenever no facts record is supplied, regardless of whether `facts_hash` is set.
    #[test]
    fn facts_state_absent_when_none_supplied(
        world_id in any::<[u8; 32]>(),
        facts_hash in prop::option::of(any::<[u8; 32]>()),
    ) {
        let ann = Announcement {
            world_id,
            name: "NoFacts".to_owned(),
            description: "absent".to_owned(),
            subject: Subject::Endpoint {
                node_id: [1; 32],
                relay: None,
            },
            occupancy: Occupancy::HasRoom,
            tags: Vec::new(),
            visibility: Visibility::Unlisted,
            issued_at: 100,
            expires_at: 200,
            seq: 1,
            facts_hash,
        };
        let state = facts_state(&ann, None);
        prop_assert_eq!(state.clone(), FactsState::Absent);
        prop_assert!(!state.is_verified());
        prop_assert_eq!(state.disclosure(), FACTS_ABSENT_DISCLOSURE);
    }

    /// `arbitrate` selects the highest valid `seq` regardless of input offer
    /// order, breaks equal-`seq` ties in canonical §6 `Layer` order (`Invite` <
    /// `Pkarr` < `Registry(key)`), and refuses unlisted announcements from a
    /// registry layer.
    #[test]
    fn arbitrate_picks_highest_seq_and_layer_order_tiebreak(
        seed in any::<[u8; 32]>(),
        reg_key in any::<[u8; 32]>(),
        seq_invite in 1_u64..100,
        seq_pkarr in 1_u64..100,
        seq_reg in 1_u64..100,
        now in 1_000_u64..10_000,
    ) {
        let key = SigningKey::from_bytes(&seed);
        let world_id = key.verifying_key().to_bytes();

        let ann_inv = sign_announcement(&key, world_id, seq_invite, Visibility::Listed, now - 10, now + 100);
        let ann_pk = sign_announcement(&key, world_id, seq_pkarr, Visibility::Listed, now - 10, now + 100);
        let ann_reg = sign_announcement(&key, world_id, seq_reg, Visibility::Listed, now - 10, now + 100);

        // Pass offers in reverse layer order to prove arbitrate sorts canonically.
        let res = arbitrate(
            &world_id,
            vec![
                (Layer::Registry(reg_key), Offer::Announcement(ann_reg)),
                (Layer::Pkarr, Offer::Announcement(ann_pk)),
                (Layer::Invite, Offer::Announcement(ann_inv)),
            ],
            now,
        )
        .unwrap();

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

        let chosen_count = res
            .considered
            .iter()
            .filter(|(_, o)| matches!(o, Outcome::Chosen))
            .count();
        prop_assert_eq!(chosen_count, 1);

        // Registry offering an Unlisted announcement must be refused.
        let unlisted = sign_announcement(&key, world_id, max_seq + 10, Visibility::Unlisted, now - 10, now + 100);
        let err = arbitrate(
            &world_id,
            vec![(Layer::Registry(reg_key), Offer::Announcement(unlisted))],
            now,
        );
        prop_assert!(err.is_err());

        // Expired announcement on Invite layer must be refused.
        let expired = sign_announcement(&key, world_id, max_seq + 10, Visibility::Listed, now - 100, now - 1);
        let exp_err = arbitrate(
            &world_id,
            vec![(Layer::Invite, Offer::Announcement(expired))],
            now,
        );
        prop_assert!(exp_err.is_err());
    }

    /// `ClientDiscoveryConfig::subscribe` is idempotent and preserves first-seen order.
    #[test]
    fn client_discovery_config_subscribe_idempotent(
        keys in prop::collection::vec(any::<[u8; 32]>(), 0..12),
    ) {
        let mut cfg = ClientDiscoveryConfig::fresh_self_host();
        let mut expected = Vec::new();
        for k in &keys {
            cfg.subscribe(*k);
            cfg.subscribe(*k);
            if !expected.contains(k) {
                expected.push(*k);
            }
        }
        prop_assert_eq!(cfg.subscribed_registries, expected);
    }
}
