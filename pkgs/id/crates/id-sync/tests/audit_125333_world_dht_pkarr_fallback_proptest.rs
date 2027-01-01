#![cfg(feature = "dht")]
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

//! Property-based audit tests for `id_sync::world_dht::pkarr_fallback` (Run 176).
//!
//! Feature-gated behind `dht` to match `id_sync::world_dht`. Because
//! `pkarr_fallback` is a private submodule invoked by `world_dht::Network::open`
//! when no explicit address-index servers are configured, these integration
//! property tests exercise both the `Network::new` validation boundary and the
//! exact `iroh_mainline_endpoint_discovery` signed-packet, `ServerList`, and
//! `pkarr_name` primitives that `pkarr_fallback` enforces.
//!
//! Refs #18519, #2263, #4406.

use std::net::{Ipv4Addr, SocketAddrV4};

use id_sync::world_dht::Network;
use iroh_mainline_endpoint_discovery::{
    DEFAULT_INDEX_LIST_KEY, ServerList, decode_signed_packet, encode_signed_packet, pkarr_name,
};
use n0_mainline::SigningKey;
use proptest::prelude::*;

fn valid_server_ipv4() -> impl Strategy<Value = Ipv4Addr> {
    any::<[u8; 4]>()
        .prop_map(Ipv4Addr::from)
        .prop_filter("non-unspecified, non-multicast, non-broadcast IPv4", |ip| {
            !ip.is_unspecified() && !ip.is_multicast() && !ip.is_broadcast()
        })
}

fn valid_socket_v4() -> impl Strategy<Value = SocketAddrV4> {
    (valid_server_ipv4(), 1u16..=u16::MAX).prop_map(|(ip, port)| SocketAddrV4::new(ip, port))
}

#[test]
fn default_index_list_key_produces_stable_52_char_pkarr_name() {
    let name_a = pkarr_name(&DEFAULT_INDEX_LIST_KEY);
    let name_b = pkarr_name(&DEFAULT_INDEX_LIST_KEY);
    assert_eq!(name_a, name_b);
    assert_eq!(name_a.len(), 52);
    assert!(name_a.is_ascii());
}

#[test]
fn server_list_enforces_count_and_disallowed_ipv4_classes() {
    assert!(ServerList::new(vec![]).is_ok());
    assert!(
        ServerList::new(vec![
            SocketAddrV4::new(Ipv4Addr::new(1, 1, 1, 1), 6882),
            SocketAddrV4::new(Ipv4Addr::new(8, 8, 8, 8), 6882),
            SocketAddrV4::new(Ipv4Addr::new(9, 9, 9, 9), 6882),
        ])
        .is_err()
    );
    assert!(ServerList::new(vec![SocketAddrV4::new(Ipv4Addr::UNSPECIFIED, 6882)]).is_err());
    assert!(ServerList::new(vec![SocketAddrV4::new(Ipv4Addr::BROADCAST, 6882)]).is_err());
    assert!(ServerList::new(vec![SocketAddrV4::new(Ipv4Addr::new(224, 0, 0, 1), 6882)]).is_err());
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    #[test]
    fn signed_server_list_packet_roundtrips_and_rejects_wrong_key_or_tamper(
        key_seed in any::<[u8; 32]>(),
        wrong_seed in any::<[u8; 32]>(),
        addrs in prop::collection::vec(valid_socket_v4(), 1..=2),
        now_secs in 1_000_000_000u64..=4_000_000_000u64,
        flip_pos in any::<usize>(),
        flip_mask in 1u8..=u8::MAX,
    ) {
        let signing = SigningKey::from_bytes(&key_seed);
        let key = signing.verifying_key().to_bytes();
        let list = ServerList::new(addrs.clone()).unwrap();
        let seq = i64::try_from(now_secs.saturating_mul(1_000_000)).unwrap();
        let item = list.sign(&signing, seq).unwrap();

        let packet = encode_signed_packet(&item).unwrap();
        prop_assert!(packet.len() >= 32 + 73);
        prop_assert_eq!(&packet[..32], &key);

        let decoded = decode_signed_packet(&packet).unwrap();
        prop_assert_eq!(decoded.seq(), seq);
        let decoded_list = ServerList::decode(decoded.value(), &key).unwrap();
        prop_assert_eq!(decoded_list.addresses(), list.addresses());

        let wrong_key = SigningKey::from_bytes(&wrong_seed).verifying_key().to_bytes();
        if wrong_key != key {
            if let Some(wrong_list) = ServerList::decode(decoded.value(), &wrong_key) {
                prop_assert!(wrong_list.addresses().is_empty());
            }
            let mut wrong_key_packet = Vec::with_capacity(packet.len());
            wrong_key_packet.extend_from_slice(&wrong_key);
            wrong_key_packet.extend_from_slice(&packet[32..]);
            prop_assert!(decode_signed_packet(&wrong_key_packet).is_none());
        }

        let mut tampered = packet.clone();
        let body_len = tampered.len().saturating_sub(32);
        let idx = 32usize.saturating_add(flip_pos % body_len);
        tampered[idx] ^= flip_mask;
        prop_assert!(decode_signed_packet(&tampered).is_none());
    }

    #[test]
    fn pkarr_name_is_deterministic_and_injective_on_distinct_keys(
        key_a in any::<[u8; 32]>(),
        key_b in any::<[u8; 32]>(),
    ) {
        let name_a = pkarr_name(&key_a);
        let name_b = pkarr_name(&key_b);
        prop_assert_eq!(name_a.len(), 52);
        prop_assert!(name_a.is_ascii());
        prop_assert_eq!(&name_a, &pkarr_name(&key_a));
        if key_a != key_b {
            prop_assert_ne!(name_a, name_b);
        }
    }

    #[test]
    fn network_new_enforces_fallback_boundary_and_address_limits(
        seeds in prop::collection::vec(valid_socket_v4(), 0..=20),
        indexes in prop::collection::vec(valid_socket_v4(), 0..=20),
        bad_port_ip in valid_server_ipv4(),
        good_port in 1u16..=u16::MAX,
    ) {
        // Default empty seeds + empty indexes is valid and enters pkarr_fallback::discover.
        prop_assert!(Network::new(vec![], vec![]).is_ok());

        let expected_ok = (seeds.is_empty() || !indexes.is_empty())
            && seeds.len() <= 16
            && indexes.len() <= 16;
        prop_assert_eq!(Network::new(seeds, indexes).is_ok(), expected_ok);

        // Zero port or unspecified IPv4 must always be rejected.
        let zero_port = SocketAddrV4::new(bad_port_ip, 0);
        let unspec_ip = SocketAddrV4::new(Ipv4Addr::UNSPECIFIED, good_port);
        prop_assert!(Network::new(vec![], vec![zero_port]).is_err());
        prop_assert!(Network::new(vec![], vec![unspec_ip]).is_err());
        prop_assert!(
            Network::new(
                vec![zero_port],
                vec![SocketAddrV4::new(bad_port_ip, good_port)],
            )
            .is_err()
        );
    }
}
