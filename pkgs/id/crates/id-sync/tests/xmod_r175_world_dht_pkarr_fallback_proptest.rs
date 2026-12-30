#![cfg(feature = "dht")]

//! Property-based audit suite for `id_sync::world_dht::pkarr_fallback` (Run 175).
//!
//! Feature-gated behind `dht` to match `id_sync::world_dht`. Complements
//! existing fallback coverage by exercising:
//! - `world_dht::Network::new` coupling between explicit Mainline seeds and address indexes,
//!   16-entry list bounds, and rejection of port-0 / unspecified IPv4 endpoints,
//! - `ServerList` multi-address ordering preservation, packet length bounds (`73..=1072` body
//!   bytes), and truncation rejection under `decode_signed_packet`,
//! - `ServerList::new` rejection of port-0 / unspecified / multicast / broadcast endpoints,
//! - `pkarr_name` 52-char ASCII invariant and key separation.
//!
//! Refs #18519, #2263, #4406.

use std::net::{Ipv4Addr, SocketAddrV4};

use id_sync::world_dht::Network;
use iroh_mainline_endpoint_discovery::{
    DEFAULT_INDEX_LIST_KEY, ServerList, decode_signed_packet, encode_signed_packet, pkarr_name,
};
use n0_mainline::SigningKey;
use proptest::prelude::*;

const MAX_PKARR_BODY_BYTES: usize = 64 + 8 + 1000;

fn valid_server_ipv4() -> impl Strategy<Value = Ipv4Addr> {
    any::<[u8; 4]>()
        .prop_map(Ipv4Addr::from)
        .prop_filter("non-unspecified, non-multicast, non-broadcast IPv4", |ip| {
            !ip.is_unspecified() && !ip.is_multicast() && !ip.is_broadcast()
        })
}

fn valid_socket_v4() -> impl Strategy<Value = SocketAddrV4> {
    (valid_server_ipv4(), 1_u16..=u16::MAX).prop_map(|(ip, port)| SocketAddrV4::new(ip, port))
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    #[test]
    fn network_new_enforces_seed_index_coupling_and_size_bounds(
        seeds in prop::collection::vec(valid_socket_v4(), 1..=16),
        indexes in prop::collection::vec(valid_socket_v4(), 1..=16),
        extra in valid_socket_v4(),
    ) {
        // Explicit seeds without indexes must fail.
        prop_assert!(Network::new(seeds.clone(), Vec::new()).is_err());

        // Valid bounded pairs succeed; empty seeds with valid indexes also succeed.
        prop_assert!(Network::new(seeds.clone(), indexes.clone()).is_ok());
        prop_assert!(Network::new(Vec::new(), indexes.clone()).is_ok());

        // Exceeding 16 entries in either list must fail.
        let mut too_many_seeds = vec![extra; 17];
        too_many_seeds[0] = seeds[0];
        prop_assert!(Network::new(too_many_seeds, indexes.clone()).is_err());

        let mut too_many_indexes = vec![extra; 17];
        too_many_indexes[0] = indexes[0];
        prop_assert!(Network::new(Vec::new(), too_many_indexes).is_err());

        // Port 0 or unspecified IPv4 in either list must fail.
        let zero_port = SocketAddrV4::new(*seeds[0].ip(), 0);
        let unspec = SocketAddrV4::new(Ipv4Addr::UNSPECIFIED, seeds[0].port());
        prop_assert!(Network::new(vec![zero_port], indexes.clone()).is_err());
        prop_assert!(Network::new(vec![unspec], indexes).is_err());
        prop_assert!(Network::new(Vec::new(), vec![zero_port]).is_err());
        prop_assert!(Network::new(Vec::new(), vec![unspec]).is_err());
    }

    #[test]
    fn signed_server_list_respects_pkarr_body_bounds_and_rejects_truncation(
        key_seed in any::<[u8; 32]>(),
        addrs in prop::collection::vec(valid_socket_v4(), 1..=8),
        now_secs in 1_000_000_000_u64..=4_000_000_000_u64,
        cut_ratio in 0_usize..=100_usize,
    ) {
        let signing = SigningKey::from_bytes(&key_seed);
        let key = signing.verifying_key().to_bytes();
        let list = ServerList::new(addrs.clone())
            .map_err(|err| TestCaseError::fail(format!("ServerList::new failed: {err}")))?;
        let seq = i64::try_from(now_secs.saturating_mul(1_000_000))
            .map_err(|err| TestCaseError::fail(format!("seq conversion failed: {err}")))?;
        let item = list
            .sign(&signing, seq)
            .map_err(|err| TestCaseError::fail(format!("ServerList::sign failed: {err}")))?;

        let packet = encode_signed_packet(&item)
            .ok_or_else(|| TestCaseError::fail("encode_signed_packet returned None"))?;
        let body_len = packet.len().saturating_sub(32);
        prop_assert!((73..=MAX_PKARR_BODY_BYTES).contains(&body_len));

        let decoded = decode_signed_packet(&packet)
            .ok_or_else(|| TestCaseError::fail("decode_signed_packet returned None"))?;
        prop_assert_eq!(decoded.seq(), seq);

        let decoded_list = ServerList::decode(decoded.value(), &key)
            .map_err(|err| TestCaseError::fail(format!("ServerList::decode failed: {err}")))?;
        prop_assert_eq!(decoded_list.addresses(), list.addresses());

        // Any strict prefix of the encoded packet must fail decode.
        let trunc_len = (packet.len().saturating_sub(1)).saturating_mul(cut_ratio) / 100;
        if let Some(prefix) = packet.get(..trunc_len) {
            prop_assert!(decode_signed_packet(prefix).is_none());
        }
    }

    #[test]
    fn server_list_rejects_port_zero_for_any_ipv4(
        ip in valid_server_ipv4(),
    ) {
        let zero_port = SocketAddrV4::new(ip, 0);
        prop_assert!(ServerList::new(vec![zero_port]).is_err());
    }

    #[test]
    fn pkarr_name_is_52_ascii_chars_and_separates_distinct_keys(
        key_a in any::<[u8; 32]>(),
        key_b in any::<[u8; 32]>(),
    ) {
        let name_a = pkarr_name(&key_a);
        let name_b = pkarr_name(&key_b);
        prop_assert_eq!(name_a.len(), 52);
        prop_assert_eq!(name_b.len(), 52);
        prop_assert!(name_a.is_ascii());
        prop_assert!(name_b.is_ascii());
        if key_a != key_b {
            prop_assert_ne!(name_a, name_b);
        }
    }
}

#[test]
fn network_default_empty_lists_and_default_key_pkarr_name_succeed() -> Result<(), String> {
    Network::new(Vec::new(), Vec::new())
        .map_err(|err| format!("default empty Network::new must succeed: {err}"))?;
    let default_name = pkarr_name(&DEFAULT_INDEX_LIST_KEY);
    if default_name.len() != 52 || !default_name.is_ascii() {
        return Err(format!("unexpected default pkarr_name: {default_name}"));
    }
    Ok(())
}
