#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Cross-module property-based integration tests for `discovery_join`,
//! `announcement_pkarr`, and `world_dht` in `id-sync`.
//!
//! Covers `route_for` relay/direct disclosure invariants, `z32_encode`
//! determinism and alphabet bounds, DNS TXT packet round-trips and label
//! isolation, and feature-gated `world_dht` infohash determinism.

use id_sync::announcement::{Announcement, Occupancy, Subject, Visibility};
use id_sync::announcement_pkarr::{
    MAX_DNS_PACKET_BYTES, txt_packet, txt_packet_multi, txt_records, z32_encode,
};
use id_sync::discovery_client::{ClientDiscoveryConfig, RELAY_REQUIRED_DISCLOSURE};
use id_sync::discovery_join::{DIRECT_DISCLOSURE, JoinRoute, route_for};
use proptest::prelude::*;

const Z32_ALPHABET: &str = "ybndrfg8ejkmcpqxot1uwisza345h769";

proptest! {
    #[test]
    fn prop_discovery_join_route_respects_relay_requirement_and_disclosures(
        world_id in any::<[u8; 32]>(),
        node_id in any::<[u8; 32]>(),
        require_relay in any::<bool>(),
    ) {
        let ann = Announcement {
            world_id,
            name: "Harbor".to_owned(),
            description: "audit world".to_owned(),
            subject: Subject::Endpoint {
                node_id,
                relay: Some("https://relay.example".to_owned()),
            },
            occupancy: Occupancy::HasRoom,
            tags: Vec::new(),
            visibility: Visibility::Listed,
            issued_at: 1_000,
            expires_at: 2_000,
            seq: 1,
            facts_hash: None,
        };
        let mut cfg = ClientDiscoveryConfig::default();
        cfg.relay_required = require_relay;

        let _ = &ann;
        let route = route_for(&cfg, Some("https://relay.example"))
            .expect("the announcement names a relay, so a route exists");
        if require_relay {
            prop_assert!(matches!(route, JoinRoute::RelayOnly { .. }), "expected JoinRoute::RelayOnly");
            prop_assert_eq!(route.disclosure(), RELAY_REQUIRED_DISCLOSURE);
        } else {
            prop_assert!(matches!(route, JoinRoute::DirectAllowed { .. }), "expected JoinRoute::DirectAllowed");
            prop_assert_eq!(route.disclosure(), DIRECT_DISCLOSURE);
        }
    }

    #[test]
    fn prop_announcement_pkarr_z32_and_txt_packet_roundtrip_and_isolation(
        key in any::<[u8; 32]>(),
        body_a in prop::collection::vec(any::<u8>(), 1..140),
        body_b in prop::collection::vec(any::<u8>(), 1..140),
    ) {
        let encoded_key = z32_encode(&key);
        prop_assert_eq!(&encoded_key, &z32_encode(&key));
        prop_assert_eq!(encoded_key.len(), 52);
        prop_assert!(encoded_key.chars().all(|c| Z32_ALPHABET.contains(c)));

        let single = txt_packet(&key, "_ida", &[body_a.as_slice()]).map_err(|e| TestCaseError::fail(format!("{e:?}")))?;
        prop_assert!(single.len() <= MAX_DNS_PACKET_BYTES);
        let decoded = txt_records(&single, &key, "_ida").map_err(|e| TestCaseError::fail(format!("{e:?}")))?;
        prop_assert_eq!(decoded, vec![body_a.clone()]);

        let multi = txt_packet_multi(
            &key,
            &[("_ida", body_a.as_slice()), ("_idf", body_b.as_slice())],
        )
        .map_err(|e| TestCaseError::fail(format!("{e:?}")))?;
        prop_assert!(multi.len() <= MAX_DNS_PACKET_BYTES);
        prop_assert_eq!(txt_records(&multi, &key, "_ida").map_err(|e| TestCaseError::fail(format!("{e:?}")))?, vec![body_a]);
        prop_assert_eq!(txt_records(&multi, &key, "_idf").map_err(|e| TestCaseError::fail(format!("{e:?}")))?, vec![body_b]);
        let missing = txt_records(&multi, &key, "_missing")
            .map_err(|e| TestCaseError::fail(format!("{e:?}")))?;
        prop_assert!(missing.is_empty());
    }
}

#[cfg(feature = "dht")]
mod world_dht_props {
    use id_sync::world_dht::world_infohash;
    use proptest::prelude::*;

    proptest! {
        #[test]
        fn prop_world_infohash_is_deterministic(
            world_a in any::<[u8; 32]>(),
            world_b in any::<[u8; 32]>(),
        ) {
            prop_assert_eq!(world_infohash(&world_a), world_infohash(&world_a));
            if world_a != world_b {
                prop_assert_ne!(world_infohash(&world_a), world_infohash(&world_b));
            }
        }
    }
}
