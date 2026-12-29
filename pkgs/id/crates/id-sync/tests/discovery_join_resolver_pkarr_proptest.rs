//! Property-based tests for `announcement_pkarr`, `discovery_resolver`,
//! and `discovery_join`.
//!
//! Refs #4406, #20785.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, missing_docs)]

use ed25519_dalek::SigningKey;
use id_sync::announcement::{Announcement, Occupancy, SignedAnnouncement, Subject, Visibility};
use id_sync::announcement_pkarr::{
    DEFAULT_LIFETIME_SECONDS, PkarrItem, Publisher, resolve, z32_encode,
};
use id_sync::discovery_client::{ClientDiscoveryConfig, RELAY_REQUIRED_DISCLOSURE};
use id_sync::discovery_join::{
    DIRECT_DISCLOSURE, FACTS_ABSENT_DISCLOSURE, FactsState, JoinRoute, facts_state, route_for,
};
use id_sync::discovery_resolver::{Layer, Offer, Outcome, arbitrate};
use proptest::prelude::*;

fn make_announcement(
    sk: &SigningKey,
    node_id: [u8; 32],
    relay: Option<String>,
    issued_at: u64,
    seq: u64,
) -> SignedAnnouncement {
    let ann = Announcement {
        world_id: sk.verifying_key().to_bytes(),
        name: "Test World".to_owned(),
        description: "Proptest world".to_owned(),
        subject: Subject::Endpoint { node_id, relay },
        occupancy: Occupancy::HasRoom,
        tags: vec!["proptest".to_owned()],
        visibility: Visibility::Listed,
        issued_at,
        expires_at: issued_at + DEFAULT_LIFETIME_SECONDS,
        seq,
        facts_hash: None,
    };
    SignedAnnouncement::sign(sk, ann).unwrap()
}

proptest! {
    #[test]
    fn pkarr_z32_encode_length_and_alphabet_invariant(key in any::<[u8; 32]>()) {
        let encoded = z32_encode(&key);
        prop_assert_eq!(encoded.len(), 52);
        const ALPHABET: &str = "ybndrfg8ejkmcpqxot1uwisza345h769";
        prop_assert!(encoded.chars().all(|c| ALPHABET.contains(c)));
    }

    #[test]
    fn pkarr_item_sign_relay_payload_and_resolve_roundtrip(
        seed in any::<[u8; 32]>(),
        node_id in any::<[u8; 32]>(),
        issued_at in 1_000u64..100_000,
        seq in 1u64..1_000_000,
    ) {
        let sk = SigningKey::from_bytes(&seed);
        let world_id = sk.verifying_key().to_bytes();
        let signed = make_announcement(&sk, node_id, Some("https://relay.example".to_owned()), issued_at, seq);

        let item = PkarrItem::sign(&sk, &signed).unwrap();
        let payload = item.to_relay_payload();
        let parsed = PkarrItem::from_relay_payload(&payload).unwrap();
        prop_assert_eq!(parsed.timestamp_us, item.timestamp_us);
        prop_assert_eq!(parsed.signature, item.signature);
        prop_assert!(parsed.verify(&world_id).is_ok());

        let resolved = resolve(&world_id, &payload, issued_at + 60).unwrap();
        prop_assert_eq!(resolved, signed);

        // Expired announcement is rejected
        prop_assert!(resolve(&world_id, &payload, issued_at + DEFAULT_LIFETIME_SECONDS + 1).is_err());

        // Flipping a bit in the signature fails verification
        let mut tampered = payload;
        tampered[0] ^= 0x01;
        prop_assert!(resolve(&world_id, &tampered, issued_at + 60).is_err());
    }

    #[test]
    fn pkarr_publisher_monotonic_timestamps_and_heartbeat(
        seed in any::<[u8; 32]>(),
        node_id in any::<[u8; 32]>(),
        t1_us in 1_000_000u64..10_000_000_000,
        backstep_us in 0u64..500_000,
    ) {
        let sk = SigningKey::from_bytes(&seed);
        let mut publisher = Publisher::new(sk.clone(), DEFAULT_LIFETIME_SECONDS).unwrap();
        let base_fields = Announcement {
            world_id: sk.verifying_key().to_bytes(),
            name: "Publisher World".to_owned(),
            description: "Monotonicity check".to_owned(),
            subject: Subject::Endpoint { node_id, relay: None },
            occupancy: Occupancy::HasRoom,
            tags: vec![],
            visibility: Visibility::Listed,
            issued_at: t1_us / 1_000_000,
            expires_at: t1_us / 1_000_000 + DEFAULT_LIFETIME_SECONDS,
            seq: 1,
            facts_hash: None,
        };

        let first = publisher.publish(&base_fields, t1_us).unwrap();
        let t2_us = t1_us.saturating_sub(backstep_us);
        let second = publisher.publish(&base_fields, t2_us).unwrap();
        prop_assert!(second.timestamp_us > first.timestamp_us);

        let next_hb = publisher.next_heartbeat_at().expect("heartbeat scheduled");
        prop_assert!(!publisher.due(next_hb.saturating_sub(1)));
        prop_assert!(publisher.due(next_hb));
    }

    #[test]
    fn resolver_arbitrate_picks_highest_seq_and_layer_order_tiebreak(
        seed in any::<[u8; 32]>(),
        node_id in any::<[u8; 32]>(),
        reg_key in any::<[u8; 32]>(),
        seq_invite in 1u64..500,
        seq_pkarr in 1u64..500,
        seq_reg in 1u64..500,
        issued_at in 1_000u64..50_000,
    ) {
        let sk = SigningKey::from_bytes(&seed);
        let world_id = sk.verifying_key().to_bytes();

        let a_invite = make_announcement(&sk, node_id, None, issued_at, seq_invite);
        let a_pkarr = make_announcement(&sk, node_id, None, issued_at, seq_pkarr);
        let a_reg = make_announcement(&sk, node_id, None, issued_at, seq_reg);

        let offers = vec![
            (Layer::Invite, Offer::Announcement(a_invite)),
            (Layer::Pkarr, Offer::Announcement(a_pkarr)),
            (Layer::Registry(reg_key), Offer::Announcement(a_reg)),
        ];

        let res = arbitrate(&world_id, offers, issued_at + 10).unwrap();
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
        prop_assert!(res.considered.iter().any(|(l, o)| *l == expected_layer && *o == Outcome::Chosen));
    }

    #[test]
    fn join_route_and_facts_state_disclosure_invariants(
        seed in any::<[u8; 32]>(),
        node_id in any::<[u8; 32]>(),
        relay_required in any::<bool>(),
        has_relay in any::<bool>(),
    ) {
        let config = ClientDiscoveryConfig {
            subscribed_registries: vec![],
            relay_required,
            facts_required: false,
        };
        let relay_hint = if has_relay { Some("https://relay.example") } else { None };
        let route_res = route_for(&config, relay_hint);

        match (relay_required, has_relay) {
            (true, true) => {
                let route = route_res.unwrap();
                prop_assert_eq!(route.clone(), JoinRoute::RelayOnly { relay: "https://relay.example".to_owned() });
                prop_assert!(!route.opens_direct());
                prop_assert_eq!(route.disclosure(), RELAY_REQUIRED_DISCLOSURE);
            }
            (true, false) => {
                prop_assert!(route_res.is_err());
            }
            (false, _) => {
                let route = route_res.unwrap();
                prop_assert!(route.opens_direct());
                prop_assert_eq!(route.disclosure(), DIRECT_DISCLOSURE);
            }
        }

        let sk = SigningKey::from_bytes(&seed);
        let signed = make_announcement(&sk, node_id, relay_hint.map(str::to_owned), 1_000, 1);
        let fstate = facts_state(&signed.announcement, None);
        prop_assert_eq!(fstate.clone(), FactsState::Absent);
        prop_assert!(!fstate.is_verified());
        prop_assert_eq!(fstate.disclosure(), FACTS_ABSENT_DISCLOSURE);
    }
}
