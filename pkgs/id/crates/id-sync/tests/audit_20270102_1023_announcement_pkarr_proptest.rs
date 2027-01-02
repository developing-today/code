//! Property-based tests for `id_sync::announcement_pkarr`.
//!
//! Covers `z32_encode` length and alphabet invariants, `dns_packet_len` and
//! `max_signed_announcement_bytes` exact bounds, `dns_packet`/`announcement_records`
//! and `txt_packet`/`txt_records` round-trips, `bep44_signable` framing, and
//! `PkarrItem` signing, verification, and relay-payload round-trips.

use ed25519_dalek::SigningKey;
use id_sync::announcement_pkarr::{
    MAX_DNS_PACKET_BYTES, PkarrItem, RECORD_LABEL, announcement_records, bep44_signable,
    dns_packet, dns_packet_len, max_signed_announcement_bytes, txt_packet, txt_records,
    z32_encode,
};
use proptest::prelude::*;

const Z32_CHARS: &str = "ybndrfg8ejkmcpqxot1uwisza345h769";

#[test]
fn z32_empty_and_packet_ceiling_boundaries() {
    assert_eq!(z32_encode(&[]), "");
    assert_eq!(RECORD_LABEL, "_ida");

    let max_bytes = max_signed_announcement_bytes();
    assert!(max_bytes > 0);
    assert!(dns_packet_len(max_bytes) <= MAX_DNS_PACKET_BYTES);
    assert!(dns_packet_len(max_bytes + 1) > MAX_DNS_PACKET_BYTES);

    let key = [0x42u8; 32];
    assert!(dns_packet(&key, &[]).is_err());
    let oversized = vec![0xAAu8; max_bytes + 1];
    assert!(dns_packet(&key, &oversized).is_err());
    let exact_max = vec![0x55u8; max_bytes];
    let pkt = dns_packet(&key, &exact_max);
    assert!(pkt.is_ok());
    if let Ok(bytes) = pkt {
        assert_eq!(bytes.len(), dns_packet_len(max_bytes));
        assert!(bytes.len() <= MAX_DNS_PACKET_BYTES);
    }
}

proptest! {
    #[test]
    fn z32_encode_32_bytes_has_fixed_length_and_valid_alphabet(
        key in any::<[u8; 32]>(),
    ) {
        let encoded = z32_encode(&key);
        prop_assert_eq!(encoded.len(), 52);
        prop_assert!(encoded.chars().all(|ch| Z32_CHARS.contains(ch)));
        prop_assert_eq!(z32_encode(&key), encoded);
    }

    #[test]
    fn dns_packet_and_announcement_records_round_trip(
        key in any::<[u8; 32]>(),
        payload in prop::collection::vec(any::<u8>(), 1..=600),
    ) {
        let pkt = dns_packet(&key, &payload)
            .map_err(|err| TestCaseError::fail(format!("dns_packet failed: {err}")))?;
        prop_assert_eq!(pkt.len(), dns_packet_len(payload.len()));
        prop_assert!(pkt.len() <= MAX_DNS_PACKET_BYTES);

        let extracted = announcement_records(&pkt, &key)
            .map_err(|err| TestCaseError::fail(format!("announcement_records failed: {err}")))?;
        prop_assert_eq!(extracted, vec![payload]);
    }

    #[test]
    fn txt_packet_and_txt_records_round_trip_and_reject_bad_labels(
        key in any::<[u8; 32]>(),
        label in "[a-z0-9_-]{1,16}",
        rec_a in prop::collection::vec(any::<u8>(), 1..128),
        rec_b in prop::collection::vec(any::<u8>(), 1..128),
    ) {
        let pkt = txt_packet(&key, &label, &[rec_a.as_slice(), rec_b.as_slice()])
            .map_err(|err| TestCaseError::fail(format!("txt_packet failed: {err}")))?;
        prop_assert!(pkt.len() <= MAX_DNS_PACKET_BYTES);

        let extracted = txt_records(&pkt, &key, &label)
            .map_err(|err| TestCaseError::fail(format!("txt_records failed: {err}")))?;
        prop_assert_eq!(extracted, vec![rec_a.clone(), rec_b]);

        // Invalid labels are refused fail-closed.
        prop_assert!(txt_packet(&key, "", &[rec_a.as_slice()]).is_err());
        prop_assert!(txt_packet(&key, "UPPER", &[rec_a.as_slice()]).is_err());
        prop_assert!(txt_packet(&key, "a.b", &[rec_a.as_slice()]).is_err());
    }

    #[test]
    fn pkarr_item_sign_verify_and_relay_payload_round_trip(
        seed in any::<[u8; 32]>(),
        other_seed in any::<[u8; 32]>(),
        timestamp_us in any::<u64>(),
        payload in prop::collection::vec(any::<u8>(), 1..256),
    ) {
        prop_assume!(seed != other_seed);
        let signing = SigningKey::from_bytes(&seed);
        let world_key = signing.verifying_key().to_bytes();
        let other_key = SigningKey::from_bytes(&other_seed).verifying_key().to_bytes();

        let pkt = dns_packet(&world_key, &payload)
            .map_err(|err| TestCaseError::fail(format!("dns_packet failed: {err}")))?;
        let signable = bep44_signable(timestamp_us, &pkt);
        let expected_prefix = format!("3:seqi{timestamp_us}e1:v{}:", pkt.len());
        prop_assert!(signable.starts_with(expected_prefix.as_bytes()));
        prop_assert!(signable.ends_with(&pkt));

        let item = PkarrItem::sign_packet(&signing, timestamp_us, pkt)
            .map_err(|err| TestCaseError::fail(format!("sign_packet failed: {err}")))?;
        prop_assert!(item.verify(&world_key).is_ok());
        prop_assert!(item.verify(&other_key).is_err());

        let wire = item.to_relay_payload();
        let decoded = PkarrItem::from_relay_payload(&wire)
            .map_err(|err| TestCaseError::fail(format!("from_relay_payload failed: {err}")))?;
        prop_assert_eq!(decoded, item);
    }
}
