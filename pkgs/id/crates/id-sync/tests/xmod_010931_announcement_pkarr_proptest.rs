//! Property-based audit tests for `id_sync::announcement_pkarr` (Refs #10706).
//!
//! Exercises z-base-32 encoding, DNS TXT packet framing and multi-label
//! isolation, BEP44 signable payload structure, `PkarrItem` relay
//! serialization and signature verification, `Publisher` sequence
//! monotonicity and heartbeat scheduling, and `resolve` end-to-end
//! acceptance and refusal invariants.

use ed25519_dalek::{Signer as _, SigningKey};
use id_sync::announcement::{
    Announcement, MAX_LIFETIME_SECONDS, MAX_PACKET_BYTES, Occupancy, Subject, Visibility,
};
use id_sync::announcement_pkarr::{
    DEFAULT_LIFETIME_SECONDS, DHT_RETENTION_SECONDS, MAX_DNS_PACKET_BYTES, PkarrItem, Publisher,
    RECORD_LABEL, announcement_records, bep44_signable, dns_packet, dns_packet_len,
    max_signed_announcement_bytes, resolve, txt_packet, txt_packet_multi, txt_records, z32_encode,
};
use proptest::prelude::*;

const Z32_ALPHABET: &[u8; 32] = b"ybndrfg8ejkmcpqxot1uwisza345h769";

fn sample_announcement(
    world_id: [u8; 32],
    node_id: [u8; 32],
    name: String,
    description: String,
    tags: Vec<String>,
    occupancy: Occupancy,
    visibility: Visibility,
    use_program: bool,
    program_hash: [u8; 32],
) -> Announcement {
    let subject = if use_program {
        Subject::Program {
            content_hash: program_hash,
        }
    } else {
        Subject::Endpoint {
            node_id,
            relay: Some("https://relay.example.net/".to_owned()),
        }
    };
    Announcement {
        world_id,
        name,
        description,
        subject,
        occupancy,
        tags,
        visibility,
        issued_at: 0,
        expires_at: 1,
        seq: 0,
        facts_hash: None,
    }
}

const LABEL_ALPHABET: &[u8] = b"abcdefghijklmnopqrstuvwxyz0123456789_-";

fn arb_label() -> impl Strategy<Value = String> {
    proptest::collection::vec(0_usize..LABEL_ALPHABET.len(), 1..=24).prop_map(|indices| {
        let bytes: Vec<u8> = indices.into_iter().map(|i| LABEL_ALPHABET[i]).collect();
        String::from_utf8(bytes).unwrap_or_else(|_| "_ida".to_owned())
    })
}

fn arb_occupancy() -> impl Strategy<Value = Occupancy> {
    prop_oneof![
        Just(Occupancy::HasRoom),
        Just(Occupancy::NearFull),
        Just(Occupancy::Full),
    ]
}

fn arb_visibility() -> impl Strategy<Value = Visibility> {
    prop_oneof![Just(Visibility::Unlisted), Just(Visibility::Listed)]
}

fn arb_short_ascii(max_len: usize) -> impl Strategy<Value = String> {
    proptest::collection::vec(b'a'..=b'z', 0..=max_len)
        .prop_map(|bytes| String::from_utf8(bytes).unwrap_or_default())
}

fn resign_payload(key: &SigningKey, timestamp_us: u64, dns_packet: Vec<u8>) -> Vec<u8> {
    let signature = key
        .sign(&bep44_signable(timestamp_us, &dns_packet))
        .to_bytes();
    PkarrItem {
        timestamp_us,
        dns_packet,
        signature,
    }
    .to_relay_payload()
}

proptest! {
    #[test]
    fn z32_encode_matches_length_alphabet_and_key_injectivity(
        bytes in proptest::collection::vec(any::<u8>(), 0..=96),
        key_a in any::<[u8; 32]>(),
        key_b in any::<[u8; 32]>(),
    ) {
        let encoded = z32_encode(&bytes);
        let expected_len = (bytes.len() * 8).div_ceil(5);
        prop_assert_eq!(encoded.len(), expected_len);
        for b in encoded.as_bytes() {
            prop_assert!(Z32_ALPHABET.contains(b));
        }

        let enc_a = z32_encode(&key_a);
        let enc_b = z32_encode(&key_b);
        prop_assert_eq!(enc_a.len(), 52);
        prop_assert_eq!(enc_b.len(), 52);
        if key_a == key_b {
            prop_assert_eq!(enc_a, enc_b);
        } else {
            prop_assert_ne!(enc_a, enc_b);
        }
    }

    #[test]
    fn dns_packet_roundtrips_and_matches_generic_txt_builders(
        world_key in any::<[u8; 32]>(),
        payload in proptest::collection::vec(any::<u8>(), 1..=MAX_PACKET_BYTES),
    ) {
        let Ok(pkt) = dns_packet(&world_key, &payload) else {
            return Err(TestCaseError::fail("dns_packet should succeed within budget"));
        };
        prop_assert_eq!(pkt.len(), dns_packet_len(payload.len()));
        prop_assert!(pkt.len() <= MAX_DNS_PACKET_BYTES);

        let Ok(single_txt) = txt_packet(&world_key, RECORD_LABEL, &[payload.as_slice()]) else {
            return Err(TestCaseError::fail("txt_packet should match dns_packet"));
        };
        prop_assert_eq!(&pkt, &single_txt);

        let Ok(multi_txt) = txt_packet_multi(&world_key, &[(RECORD_LABEL, payload.as_slice())]) else {
            return Err(TestCaseError::fail("txt_packet_multi should match dns_packet"));
        };
        prop_assert_eq!(&pkt, &multi_txt);

        let Ok(records) = announcement_records(&pkt, &world_key) else {
            return Err(TestCaseError::fail("announcement_records should decode valid packet"));
        };
        prop_assert_eq!(records, vec![payload]);
    }

    #[test]
    fn dns_packet_rejects_oversized_payloads(
        world_key in any::<[u8; 32]>(),
        extra in 1_usize..=128,
    ) {
        let over = vec![0x5a_u8; max_signed_announcement_bytes() + extra];
        prop_assert!(dns_packet(&world_key, &over).is_err());
    }

    #[test]
    fn txt_packet_multi_preserves_order_case_insensitivity_and_isolation(
        key in any::<[u8; 32]>(),
        other_key in any::<[u8; 32]>(),
        label_a in arb_label(),
        label_b in arb_label(),
        rec_a1 in proptest::collection::vec(any::<u8>(), 1..=180),
        rec_a2 in proptest::collection::vec(any::<u8>(), 1..=180),
        rec_b1 in proptest::collection::vec(any::<u8>(), 1..=180),
    ) {
        prop_assume!(label_a != label_b);
        prop_assume!(key != other_key);

        let entries: Vec<(&str, &[u8])> = vec![
            (label_a.as_str(), rec_a1.as_slice()),
            (label_b.as_str(), rec_b1.as_slice()),
            (label_a.as_str(), rec_a2.as_slice()),
        ];
        let Ok(pkt) = txt_packet_multi(&key, &entries) else {
            return Err(TestCaseError::fail("txt_packet_multi should fit three small records"));
        };
        prop_assert!(pkt.len() <= MAX_DNS_PACKET_BYTES);

        let Ok(found_a) = txt_records(&pkt, &key, &label_a) else {
            return Err(TestCaseError::fail("txt_records should decode label_a"));
        };
        prop_assert_eq!(found_a, vec![rec_a1.clone(), rec_a2.clone()]);

        let upper_a = label_a.to_ascii_uppercase();
        let Ok(found_upper) = txt_records(&pkt, &key, &upper_a) else {
            return Err(TestCaseError::fail("txt_records should match uppercase label"));
        };
        prop_assert_eq!(found_upper, vec![rec_a1, rec_a2]);

        let Ok(found_b) = txt_records(&pkt, &key, &label_b) else {
            return Err(TestCaseError::fail("txt_records should decode label_b"));
        };
        prop_assert_eq!(found_b, vec![rec_b1]);

        let Ok(found_other_key) = txt_records(&pkt, &other_key, &label_a) else {
            return Err(TestCaseError::fail("txt_records with other key should return empty"));
        };
        prop_assert!(found_other_key.is_empty());

        let mut with_trailing = pkt.clone();
        with_trailing.push(0);
        prop_assert!(txt_records(&with_trailing, &key, &label_a).is_err());

        let truncated = &pkt[..pkt.len() - 1];
        prop_assert!(txt_records(truncated, &key, &label_a).is_err());
    }

    #[test]
    fn pkarr_item_relay_roundtrip_and_single_bit_sensitivity(
        key_seed in any::<[u8; 32]>(),
        other_seed in any::<[u8; 32]>(),
        timestamp_us in any::<u64>(),
        record in proptest::collection::vec(any::<u8>(), 1..=300),
        flip_selector in any::<usize>(),
        bit_index in 0_u8..8,
    ) {
        let key = SigningKey::from_bytes(&key_seed);
        let world_key = key.verifying_key().to_bytes();
        let Ok(dns) = dns_packet(&world_key, &record) else {
            return Err(TestCaseError::fail("dns_packet should succeed"));
        };
        let signable = bep44_signable(timestamp_us, &dns);
        let prefix = format!("3:seqi{timestamp_us}e1:v{}:", dns.len());
        prop_assert!(signable.starts_with(prefix.as_bytes()));
        prop_assert!(signable.ends_with(&dns));
        prop_assert_eq!(signable.len(), prefix.len() + dns.len());

        let Ok(item) = PkarrItem::sign_packet(&key, timestamp_us, dns) else {
            return Err(TestCaseError::fail("sign_packet should succeed"));
        };
        prop_assert!(item.verify(&world_key).is_ok());

        let payload = item.to_relay_payload();
        let Ok(decoded) = PkarrItem::from_relay_payload(&payload) else {
            return Err(TestCaseError::fail("from_relay_payload should decode valid payload"));
        };
        prop_assert_eq!(&decoded, &item);

        let mut modified = payload.clone();
        let idx = flip_selector % modified.len();
        modified[idx] ^= 1_u8 << bit_index;
        if let Ok(altered_item) = PkarrItem::from_relay_payload(&modified) {
            prop_assert!(altered_item.verify(&world_key).is_err());
        }

        let other_key = SigningKey::from_bytes(&other_seed).verifying_key().to_bytes();
        if other_key != world_key {
            prop_assert!(item.verify(&other_key).is_err());
        }
    }

    #[test]
    fn publisher_monotonic_seq_heartbeat_and_resolve_expiry(
        world_seed in any::<[u8; 32]>(),
        node_seed in any::<[u8; 32]>(),
        program_hash in any::<[u8; 32]>(),
        lifetime in 1_u64..=MAX_LIFETIME_SECONDS,
        timestamps in proptest::collection::vec(0_u64..=2_000_000_000_000_000_u64, 1..=5),
        name in arb_short_ascii(24),
        description in arb_short_ascii(64),
        tags in proptest::collection::vec(arb_short_ascii(12), 0..=4),
        occupancy in arb_occupancy(),
        visibility in arb_visibility(),
        use_program in any::<bool>(),
    ) {
        let key = SigningKey::from_bytes(&world_seed);
        let world_key = key.verifying_key().to_bytes();
        let node_key = SigningKey::from_bytes(&node_seed).verifying_key().to_bytes();
        prop_assume!(use_program || node_key != world_key);

        let fields = sample_announcement(
            world_key,
            node_key,
            name,
            description,
            tags,
            occupancy,
            visibility,
            use_program,
            program_hash,
        );

        let Ok(mut publisher) = Publisher::new(key, lifetime) else {
            return Err(TestCaseError::fail("Publisher::new should accept valid lifetime"));
        };
        let expected_hb = (lifetime.min(DHT_RETENTION_SECONDS) / 2).max(1);
        prop_assert_eq!(publisher.heartbeat_seconds(), expected_hb);
        prop_assert_eq!(publisher.next_heartbeat_at(), None);
        prop_assert!(publisher.due(0));

        let mut prev_seq: Option<u64> = None;
        for now_us in timestamps {
            let Ok(item) = publisher.publish(&fields, now_us) else {
                return Err(TestCaseError::fail("publish should succeed for valid fields"));
            };
            if let Some(prev) = prev_seq {
                prop_assert!(item.timestamp_us > prev);
            }
            prev_seq = Some(item.timestamp_us);

            let now_sec = now_us / 1_000_000;
            let next_hb = now_sec + expected_hb;
            prop_assert_eq!(publisher.next_heartbeat_at(), Some(next_hb));
            prop_assert!(!publisher.due(next_hb - 1));
            prop_assert!(publisher.due(next_hb));

            let relay_payload = item.to_relay_payload();
            let Ok(resolved) = resolve(&world_key, &relay_payload, now_sec) else {
                return Err(TestCaseError::fail("resolve should accept fresh published item"));
            };
            prop_assert_eq!(resolved.announcement.world_id, world_key);
            prop_assert_eq!(resolved.announcement.seq, item.timestamp_us);
            prop_assert_eq!(resolved.announcement.issued_at, now_sec);
            prop_assert_eq!(resolved.announcement.expires_at, now_sec + lifetime);

            let last_valid = now_sec + lifetime - 1;
            prop_assert!(resolve(&world_key, &relay_payload, last_valid).is_ok());
            prop_assert!(resolve(&world_key, &relay_payload, now_sec + lifetime).is_err());
        }
    }

    #[test]
    fn publisher_refusals_preserve_state_and_resolve_rejects_seq_skew(
        world_seed in any::<[u8; 32]>(),
        other_seed in any::<[u8; 32]>(),
        node_seed in any::<[u8; 32]>(),
        now_us in 1_000_000_u64..=2_000_000_000_000_000_u64,
        skew in 1_u64..=10_000,
    ) {
        let key = SigningKey::from_bytes(&world_seed);
        let world_key = key.verifying_key().to_bytes();
        let other_key = SigningKey::from_bytes(&other_seed).verifying_key().to_bytes();
        let node_key = SigningKey::from_bytes(&node_seed).verifying_key().to_bytes();
        prop_assume!(world_key != other_key);
        prop_assume!(world_key != node_key);

        let Ok(mut publisher) = Publisher::new(key.clone(), DEFAULT_LIFETIME_SECONDS) else {
            return Err(TestCaseError::fail("Publisher::new should succeed"));
        };

        let foreign = sample_announcement(
            other_key,
            node_key,
            "world".to_owned(),
            "desc".to_owned(),
            vec![],
            Occupancy::HasRoom,
            Visibility::Listed,
            false,
            [0; 32],
        );
        prop_assert!(publisher.publish(&foreign, now_us).is_err());
        prop_assert_eq!(publisher.next_heartbeat_at(), None);

        let shared_endpoint = sample_announcement(
            world_key,
            world_key,
            "world".to_owned(),
            "desc".to_owned(),
            vec![],
            Occupancy::HasRoom,
            Visibility::Listed,
            false,
            [0; 32],
        );
        prop_assert!(publisher.publish(&shared_endpoint, now_us).is_err());
        prop_assert_eq!(publisher.next_heartbeat_at(), None);

        let valid = sample_announcement(
            world_key,
            node_key,
            "world".to_owned(),
            "desc".to_owned(),
            vec!["tag".to_owned()],
            Occupancy::HasRoom,
            Visibility::Listed,
            false,
            [0; 32],
        );
        let Ok(item) = publisher.publish(&valid, now_us) else {
            return Err(TestCaseError::fail("valid publish should succeed"));
        };
        let now_sec = now_us / 1_000_000;
        let skewed_ts = item.timestamp_us.wrapping_add(skew);
        let skewed_payload = resign_payload(&key, skewed_ts, item.dns_packet.clone());
        prop_assert!(resolve(&world_key, &skewed_payload, now_sec).is_err());
    }
}

#[test]
fn boundary_checks_for_budget_empty_and_invalid_inputs() -> Result<(), String> {
    if max_signed_announcement_bytes() != MAX_PACKET_BYTES {
        return Err(format!(
            "expected max_signed_announcement_bytes() == {MAX_PACKET_BYTES}, got {}",
            max_signed_announcement_bytes()
        ));
    }
    let key = SigningKey::from_bytes(&[11_u8; 32]);
    let wk = key.verifying_key().to_bytes();

    if dns_packet(&wk, &[]).is_ok() {
        return Err("empty dns_packet must fail".to_owned());
    }
    if txt_packet(&wk, "", &[b"a".as_slice()]).is_ok() {
        return Err("empty label must fail".to_owned());
    }
    if txt_packet(&wk, "_IDA", &[b"a".as_slice()]).is_ok() {
        return Err("uppercase label must fail".to_owned());
    }
    let long_label = "a".repeat(64);
    if txt_packet(&wk, &long_label, &[b"a".as_slice()]).is_ok() {
        return Err("64-byte label must fail".to_owned());
    }
    if Publisher::new(key.clone(), 0).is_ok() {
        return Err("zero lifetime must fail".to_owned());
    }
    if Publisher::new(key, MAX_LIFETIME_SECONDS + 1).is_ok() {
        return Err("over-max lifetime must fail".to_owned());
    }

    let empty_txt = txt_packet(&wk, "_idg", &[]).map_err(|e| e.to_string())?;
    let empty_decoded = txt_records(&empty_txt, &wk, "_idg").map_err(|e| e.to_string())?;
    if !empty_decoded.is_empty() {
        return Err("zero-record txt_packet should decode to empty vec".to_owned());
    }
    if PkarrItem::sign_packet(&SigningKey::from_bytes(&[11_u8; 32]), 1, empty_txt).is_ok() {
        return Err("12-byte header-only DNS packet must be rejected by sign_packet".to_owned());
    }
    if PkarrItem::from_relay_payload(&[0_u8; 72]).is_ok() {
        return Err("72-byte relay payload without DNS bytes must fail".to_owned());
    }
    Ok(())
}
