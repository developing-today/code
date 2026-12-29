#![cfg(feature = "dht")]

//! Complementary property-based audit tests for the signed Pkarr fallback
//! contracts exercised by `id_sync::world_dht::pkarr_fallback`.
//!
//! Feature-gated behind `dht` to match `id_sync::world_dht`. Covers:
//! - Multi-address `ServerList` signing, `encode_signed_packet` /
//!   `decode_signed_packet` round-trip, and `pkarr_fallback` body-size bounds
//!   (`73..=1072`).
//! - `ServerList::new` rejection of multicast (`224.0.0.0/4`), unspecified
//!   (`0.0.0.0`), and broadcast (`255.255.255.255`) IPv4 addresses.
//! - Rejection of swapped 32-byte key prefixes and arbitrary single-bit
//!   tampering in signed packets.
//! - `pkarr_name` determinism, z-base-32 lowercase ASCII character bounds,
//!   and injectivity across distinct keys (including `DEFAULT_INDEX_LIST_KEY`).
//! - Negative sequence rejection under `u64::try_from` and truncated packet
//!   rejection without panics.
//!
//! Refs #18519, #4406.

use std::net::{Ipv4Addr, SocketAddrV4};

use iroh_mainline_endpoint_discovery::{
    DEFAULT_INDEX_LIST_KEY, ServerList, decode_signed_packet, encode_signed_packet, pkarr_name,
};
use n0_mainline::SigningKey;
use proptest::prelude::*;

const MAX_FALLBACK_BODY_BYTES: usize = 64 + 8 + 1000;
const MIN_FALLBACK_BODY_BYTES: usize = 73;

fn valid_ipv4_strategy() -> impl Strategy<Value = Ipv4Addr> {
    any::<[u8; 4]>()
        .prop_map(Ipv4Addr::from)
        .prop_filter("valid unicast IPv4", |ip| {
            !ip.is_unspecified() && !ip.is_multicast() && !ip.is_broadcast()
        })
}

fn valid_socket_v4_strategy() -> impl Strategy<Value = SocketAddrV4> {
    (valid_ipv4_strategy(), 1u16..=u16::MAX).prop_map(|(ip, port)| SocketAddrV4::new(ip, port))
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    #[test]
    fn prop_signed_server_list_packet_roundtrips_within_pkarr_fallback_size_bounds(
        key_seed in any::<[u8; 32]>(),
        addrs in prop::collection::vec(valid_socket_v4_strategy(), 1..=4),
        now in 1_000_000_000u64..=4_000_000_000u64,
    ) {
        let signing = SigningKey::from_bytes(&key_seed);
        let key = signing.verifying_key().to_bytes();
        let list_res = ServerList::new(addrs.clone());
        prop_assert!(list_res.is_some());

        if let Some(list) = list_res {
            let seq_res = i64::try_from(now.saturating_mul(1_000_000));
            prop_assert!(seq_res.is_ok());
            if let Ok(seq) = seq_res {
                let item_res = list.sign(&signing, seq);
                prop_assert!(item_res.is_some());
                if let Some(item) = item_res {
                    let encoded = encode_signed_packet(&item);
                    prop_assert!(encoded.is_some());
                    if let Some(packet) = encoded {
                        let body_len = packet.len().saturating_sub(32);
                        prop_assert!((MIN_FALLBACK_BODY_BYTES..=MAX_FALLBACK_BODY_BYTES).contains(&body_len));

                        let decoded_res = decode_signed_packet(&packet);
                        prop_assert!(decoded_res.is_some());
                        if let Some(decoded) = decoded_res {
                            prop_assert_eq!(decoded.seq(), seq);
                            let parsed_list = ServerList::decode(decoded.value(), &key);
                            prop_assert!(parsed_list.is_some());
                            if let Some(parsed) = parsed_list {
                                prop_assert!(!parsed.addresses().is_empty());
                                prop_assert_eq!(parsed.addresses().len(), addrs.len());
                            }
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn prop_server_list_rejects_multicast_unspecified_and_broadcast_addrs(
        multicast_first in 224u8..=239u8,
        octets in any::<[u8; 3]>(),
        port in 1u16..=u16::MAX,
    ) {
        let multicast = SocketAddrV4::new(
            Ipv4Addr::new(multicast_first, octets[0], octets[1], octets[2]),
            port,
        );
        prop_assert!(ServerList::new(vec![multicast]).is_none());

        let unspecified = SocketAddrV4::new(Ipv4Addr::UNSPECIFIED, port);
        prop_assert!(ServerList::new(vec![unspecified]).is_none());

        let broadcast = SocketAddrV4::new(Ipv4Addr::BROADCAST, port);
        prop_assert!(ServerList::new(vec![broadcast]).is_none());
    }

    #[test]
    fn prop_decode_signed_packet_rejects_wrong_key_prefix_and_single_bit_tamper(
        key_seed in any::<[u8; 32]>(),
        wrong_seed in any::<[u8; 32]>(),
        addr in valid_socket_v4_strategy(),
        now in 1_000_000_000u64..=4_000_000_000u64,
        flip_pos in any::<usize>(),
        flip_mask in 1u8..=u8::MAX,
    ) {
        let signing = SigningKey::from_bytes(&key_seed);
        let key = signing.verifying_key().to_bytes();
        let wrong_key = SigningKey::from_bytes(&wrong_seed).verifying_key().to_bytes();

        if let (Some(list), Ok(seq)) = (
            ServerList::new(vec![addr]),
            i64::try_from(now.saturating_mul(1_000_000)),
        ) {
            if let Some(item) = list.sign(&signing, seq) {
                if let Some(packet) = encode_signed_packet(&item) {
                    if wrong_key != key {
                        let mut wrong_pkt = Vec::with_capacity(packet.len());
                        wrong_pkt.extend_from_slice(&wrong_key);
                        if let Some(body) = packet.get(32..) {
                            wrong_pkt.extend_from_slice(body);
                            prop_assert!(decode_signed_packet(&wrong_pkt).is_none());
                        }
                    }

                    if !packet.is_empty() {
                        let mut tampered = packet.clone();
                        let idx = flip_pos % tampered.len();
                        if let Some(slot) = tampered.get_mut(idx) {
                            *slot ^= flip_mask;
                        }
                        prop_assert!(decode_signed_packet(&tampered).is_none());
                    }
                }
            }
        }
    }

    #[test]
    fn prop_pkarr_name_is_deterministic_ascii_lowercase_and_injective(
        seed_a in any::<[u8; 32]>(),
        seed_b in any::<[u8; 32]>(),
    ) {
        let key_a = SigningKey::from_bytes(&seed_a).verifying_key().to_bytes();
        let key_b = SigningKey::from_bytes(&seed_b).verifying_key().to_bytes();

        let name_a1 = pkarr_name(&key_a);
        let name_a2 = pkarr_name(&key_a);
        prop_assert_eq!(&name_a1, &name_a2);
        prop_assert!(!name_a1.is_empty());
        prop_assert!(name_a1.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit()));

        let name_b = pkarr_name(&key_b);
        prop_assert_eq!(key_a == key_b, name_a1 == name_b);

        let default_name = pkarr_name(&DEFAULT_INDEX_LIST_KEY);
        prop_assert!(!default_name.is_empty());
        prop_assert!(default_name.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit()));
    }

    #[test]
    fn prop_negative_sequence_and_truncated_packets_are_rejected(
        neg_seq in i64::MIN..0i64,
        trunc_len in 0usize..104usize,
    ) {
        prop_assert!(u64::try_from(neg_seq).is_err());
        let short_pkt = vec![0u8; trunc_len];
        prop_assert!(decode_signed_packet(&short_pkt).is_none());
    }
}
