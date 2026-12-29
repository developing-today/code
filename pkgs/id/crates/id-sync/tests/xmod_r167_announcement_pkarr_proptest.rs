//! Property-based tests for `id_sync::announcement_pkarr` (Refs #10706).
//!
//! Covers `z32_encode` alphabet/length/injectivity, `dns_packet_len` and
//! `max_signed_announcement_bytes` ceiling, `dns_packet`/`announcement_records`
//! multi-chunk roundtrips, `txt_packet`/`txt_packet_multi`/`txt_records` label
//! validation and isolation, `bep44_signable` bencode formatting, `PkarrItem`
//! signing/relay-payload/verify tamper detection, and `Publisher` lifetime and
//! heartbeat invariants.

use ed25519_dalek::SigningKey;
use id_sync::announcement::MAX_LIFETIME_SECONDS;
use id_sync::announcement_pkarr::{
    DHT_RETENTION_SECONDS, MAX_DNS_PACKET_BYTES, PkarrItem, Publisher, announcement_records,
    bep44_signable, dns_packet, dns_packet_len, max_signed_announcement_bytes, txt_packet,
    txt_packet_multi, txt_records, z32_encode,
};
use proptest::prelude::*;

const Z32_CHARS: &str = "ybndrfg8ejkmcpqxot1uwisza345h769";

fn arb_dns_label() -> impl Strategy<Value = String> {
    "[a-z0-9_-]{1,16}"
}

proptest! {
    #[test]
    fn prop_z32_encode_32_byte_key_format_and_injectivity(
        k1 in any::<[u8; 32]>(),
        k2 in any::<[u8; 32]>(),
    ) {
        let e1 = z32_encode(&k1);
        let e2 = z32_encode(&k2);
        prop_assert_eq!(e1.len(), 52);
        prop_assert!(e1.chars().all(|c| Z32_CHARS.contains(c)));
        prop_assert_eq!(k1 == k2, e1 == e2);
    }

    #[test]
    fn prop_dns_packet_len_and_ceiling_boundaries(
        world_key in any::<[u8; 32]>(),
        len in 1usize..=max_signed_announcement_bytes(),
    ) {
        let max_len = max_signed_announcement_bytes();
        prop_assert!(dns_packet_len(max_len) <= MAX_DNS_PACKET_BYTES);
        prop_assert!(dns_packet_len(max_len + 1) > MAX_DNS_PACKET_BYTES);

        let payload = vec![0xab_u8; len];
        let Ok(pkt) = dns_packet(&world_key, &payload) else {
            prop_assert!(false, "dns_packet rejected in-budget payload of len {len}");
            return Ok(());
        };
        prop_assert_eq!(pkt.len(), dns_packet_len(len));
        prop_assert!(pkt.len() <= MAX_DNS_PACKET_BYTES);

        prop_assert!(dns_packet(&world_key, &[]).is_err());
        let oversized = vec![0xcd_u8; max_len + 1];
        prop_assert!(dns_packet(&world_key, &oversized).is_err());
    }

    #[test]
    fn prop_dns_packet_and_announcement_records_roundtrip(
        world_key in any::<[u8; 32]>(),
        other_key in any::<[u8; 32]>(),
        payload in prop::collection::vec(any::<u8>(), 1..=600),
    ) {
        prop_assume!(world_key != other_key);
        let Ok(pkt) = dns_packet(&world_key, &payload) else {
            prop_assert!(false, "dns_packet failed for valid payload");
            return Ok(());
        };
        let Ok(records) = announcement_records(&pkt, &world_key) else {
            prop_assert!(false, "announcement_records failed");
            return Ok(());
        };
        prop_assert_eq!(records, vec![payload]);

        // Querying under a different key finds no matching records.
        let Ok(other_records) = announcement_records(&pkt, &other_key) else {
            prop_assert!(false, "announcement_records failed for other key");
            return Ok(());
        };
        prop_assert!(other_records.is_empty());
    }

    #[test]
    fn prop_txt_packet_roundtrip_and_invalid_label_rejection(
        key in any::<[u8; 32]>(),
        label in arb_dns_label(),
        r1 in prop::collection::vec(any::<u8>(), 1..120),
        r2 in prop::collection::vec(any::<u8>(), 1..120),
    ) {
        let Ok(pkt) = txt_packet(&key, &label, &[r1.as_slice(), r2.as_slice()]) else {
            prop_assert!(false, "txt_packet failed for valid records");
            return Ok(());
        };
        let Ok(found) = txt_records(&pkt, &key, &label) else {
            prop_assert!(false, "txt_records failed");
            return Ok(());
        };
        prop_assert_eq!(found, vec![r1.clone(), r2]);

        // Case-insensitive label lookup.
        let upper = label.to_ascii_uppercase();
        let Ok(found_upper) = txt_records(&pkt, &key, &upper) else {
            prop_assert!(false, "case-insensitive txt_records failed");
            return Ok(());
        };
        prop_assert_eq!(found_upper.len(), 2);

        // Invalid labels and empty records fail.
        prop_assert!(txt_packet(&key, "", &[r1.as_slice()]).is_err());
        prop_assert!(txt_packet(&key, "BAD", &[r1.as_slice()]).is_err());
        prop_assert!(txt_packet(&key, "a.b", &[r1.as_slice()]).is_err());
        prop_assert!(txt_packet(&key, &label, &[&[]]).is_err());
    }

    #[test]
    fn prop_txt_packet_multi_isolates_labels(
        key in any::<[u8; 32]>(),
        l1 in arb_dns_label(),
        l2 in arb_dns_label(),
        b1 in prop::collection::vec(any::<u8>(), 1..120),
        b2 in prop::collection::vec(any::<u8>(), 1..120),
    ) {
        prop_assume!(l1 != l2);
        let Ok(pkt) = txt_packet_multi(&key, &[(&l1, b1.as_slice()), (&l2, b2.as_slice())]) else {
            prop_assert!(false, "txt_packet_multi failed");
            return Ok(());
        };
        let Ok(out1) = txt_records(&pkt, &key, &l1) else {
            prop_assert!(false, "txt_records l1 failed");
            return Ok(());
        };
        let Ok(out2) = txt_records(&pkt, &key, &l2) else {
            prop_assert!(false, "txt_records l2 failed");
            return Ok(());
        };
        prop_assert_eq!(out1, vec![b1]);
        prop_assert_eq!(out2, vec![b2]);
    }

    #[test]
    fn prop_bep44_signable_format_and_sensitivity(
        ts in any::<u64>(),
        dns in prop::collection::vec(any::<u8>(), 1..128),
    ) {
        let signable = bep44_signable(ts, &dns);
        let prefix = format!("3:seqi{ts}e1:v{}:", dns.len());
        prop_assert!(signable.starts_with(prefix.as_bytes()));
        prop_assert!(signable.ends_with(&dns));
        prop_assert_eq!(signable.len(), prefix.len() + dns.len());
        prop_assert_ne!(signable, bep44_signable(ts.wrapping_add(1), &dns));
    }

    #[test]
    fn prop_pkarr_item_sign_relay_roundtrip_and_tamper_rejection(
        seed in any::<[u8; 32]>(),
        other_seed in any::<[u8; 32]>(),
        ts in any::<u64>(),
        payload in prop::collection::vec(any::<u8>(), 1..200),
        sig_bit in 0u8..8u8,
    ) {
        prop_assume!(seed != other_seed);
        let sk = SigningKey::from_bytes(&seed);
        let vk = sk.verifying_key().to_bytes();
        let other_vk = SigningKey::from_bytes(&other_seed).verifying_key().to_bytes();

        let Ok(pkt) = dns_packet(&vk, &payload) else {
            prop_assert!(false, "dns_packet failed");
            return Ok(());
        };
        let Ok(item) = PkarrItem::sign_packet(&sk, ts, pkt) else {
            prop_assert!(false, "sign_packet failed");
            return Ok(());
        };
        prop_assert!(item.verify(&vk).is_ok());
        prop_assert!(item.verify(&other_vk).is_err());

        let wire = item.to_relay_payload();
        let Ok(decoded) = PkarrItem::from_relay_payload(&wire) else {
            prop_assert!(false, "from_relay_payload failed");
            return Ok(());
        };
        prop_assert_eq!(&decoded, &item);
        prop_assert!(decoded.verify(&vk).is_ok());

        let mut tampered_sig = item.clone();
        tampered_sig.signature[0] ^= 1u8 << sig_bit;
        prop_assert!(tampered_sig.verify(&vk).is_err());

        let mut tampered_ts = item;
        tampered_ts.timestamp_us = tampered_ts.timestamp_us.wrapping_add(1);
        prop_assert!(tampered_ts.verify(&vk).is_err());
    }

    #[test]
    fn prop_relay_payload_and_txt_records_reject_framing_errors(
        world_key in any::<[u8; 32]>(),
        short_len in 0usize..=72usize,
        payload in prop::collection::vec(any::<u8>(), 1..64),
    ) {
        let short_buf = vec![0u8; short_len];
        prop_assert!(PkarrItem::from_relay_payload(&short_buf).is_err());

        let too_large = vec![0u8; 72 + MAX_DNS_PACKET_BYTES + 1];
        prop_assert!(PkarrItem::from_relay_payload(&too_large).is_err());

        let Ok(mut pkt) = dns_packet(&world_key, &payload) else {
            prop_assert!(false, "dns_packet failed");
            return Ok(());
        };
        let mut with_trailing = pkt.clone();
        with_trailing.push(0);
        prop_assert!(announcement_records(&with_trailing, &world_key).is_err());

        pkt.pop();
        prop_assert!(announcement_records(&pkt, &world_key).is_err());
    }

    #[test]
    fn prop_publisher_lifetime_and_heartbeat_invariants(
        seed in any::<[u8; 32]>(),
        lifetime in 1u64..=MAX_LIFETIME_SECONDS,
        now in any::<u64>(),
    ) {
        prop_assert!(Publisher::new(SigningKey::from_bytes(&seed), 0).is_err());
        prop_assert!(
            Publisher::new(SigningKey::from_bytes(&seed), MAX_LIFETIME_SECONDS + 1).is_err()
        );

        let Ok(pub_state) = Publisher::new(SigningKey::from_bytes(&seed), lifetime) else {
            prop_assert!(false, "Publisher::new failed for valid lifetime {lifetime}");
            return Ok(());
        };
        let expected_hb = (lifetime.min(DHT_RETENTION_SECONDS) / 2).max(1);
        prop_assert_eq!(pub_state.heartbeat_seconds(), expected_hb);
        prop_assert!(pub_state.heartbeat_seconds() >= 1);
        prop_assert!(pub_state.heartbeat_seconds() <= DHT_RETENTION_SECONDS / 2);
        prop_assert_eq!(pub_state.next_heartbeat_at(), None);
        prop_assert!(pub_state.due(now));
    }
}
