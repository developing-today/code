//! Property-based tests for `announcement`, `announcement_pkarr`, and `announcement_relay`.
//!
//! Producer batch `20261224-162504` (Run 60, Rank #1).

use id_sync::announcement::{MAX_LIFETIME_SECONDS, MAX_NAME_CHARS, MAX_TAGS};
use id_sync::announcement_pkarr::{
    MAX_DNS_PACKET_BYTES, RECORD_LABEL, bep44_signable, dns_packet, dns_packet_len,
    max_signed_announcement_bytes, txt_packet, txt_records, z32_encode,
};
use id_sync::announcement_relay::{DEVELOPING_TODAY_RELAY, RelaySinks};
use proptest::prelude::*;

const Z32_ALPHABET: &[u8] = b"ybndrfg8ejkmcpqxot1uwisza345h769";

proptest! {
    #[test]
    fn prop_z32_encode_determinism_length_and_alphabet(bytes in prop::collection::vec(any::<u8>(), 0..=128)) {
        let encoded = z32_encode(&bytes);
        prop_assert_eq!(&encoded, &z32_encode(&bytes));
        let expected_len = (bytes.len() * 8).div_ceil(5);
        prop_assert_eq!(encoded.len(), expected_len);
        prop_assert!(encoded.bytes().all(|b| Z32_ALPHABET.contains(&b)));
    }

    #[test]
    fn prop_dns_packet_roundtrip_and_length_bound(
        world_key in any::<[u8; 32]>(),
        payload in prop::collection::vec(any::<u8>(), 0..=max_signed_announcement_bytes()),
    ) {
        let packet = dns_packet(&world_key, &payload)
            .expect("payload within max_signed_announcement_bytes must encode");
        prop_assert_eq!(packet.len(), dns_packet_len(payload.len()));
        prop_assert!(packet.len() <= MAX_DNS_PACKET_BYTES);

        let decoded = txt_records(&packet, &world_key, RECORD_LABEL)
            .expect("encoded announcement DNS packet must decode");
        prop_assert_eq!(decoded, vec![payload]);
    }

    #[test]
    fn prop_txt_packet_roundtrip_multi_record(
        key in any::<[u8; 32]>(),
        r1 in prop::collection::vec(any::<u8>(), 1..=64),
        r2 in prop::collection::vec(any::<u8>(), 1..=64),
    ) {
        let packet = txt_packet(&key, RECORD_LABEL, &[r1.as_slice(), r2.as_slice()])
            .expect("small two-record TXT packet must fit in DNS budget");
        prop_assert!(packet.len() <= MAX_DNS_PACKET_BYTES);
        let decoded = txt_records(&packet, &key, RECORD_LABEL)
            .expect("encoded TXT packet must decode");
        prop_assert_eq!(decoded, vec![r1, r2]);
    }

    #[test]
    fn prop_bep44_signable_format_and_sensitivity(
        ts1 in any::<u64>(),
        ts2 in any::<u64>(),
        dns1 in prop::collection::vec(any::<u8>(), 0..=128),
        dns2 in prop::collection::vec(any::<u8>(), 0..=128),
    ) {
        let s1 = bep44_signable(ts1, &dns1);
        prop_assert_eq!(&s1, &bep44_signable(ts1, &dns1));
        let prefix = format!("3:seqi{ts1}e1:v{}:", dns1.len());
        prop_assert!(s1.starts_with(prefix.as_bytes()));
        prop_assert!(s1.ends_with(&dns1));
        prop_assert_eq!(s1.len(), prefix.len() + dns1.len());

        if ts1 != ts2 || dns1 != dns2 {
            prop_assert_ne!(s1, bep44_signable(ts2, &dns2));
        }
    }

    #[test]
    fn prop_relay_sinks_rejects_non_https_and_deduplicates(
        host in "[a-z][a-z0-9]{1,12}",
        path in "[a-z]{1,8}",
    ) {
        let https_url = format!("https://{host}.example.org/{path}");
        let with_slash = format!("{https_url}/");
        let sinks = RelaySinks::new([https_url.as_str(), with_slash.as_str()])
            .expect("valid https relay URLs must be accepted");
        prop_assert_eq!(sinks.bases().len(), 1);
        prop_assert!(!sinks.bases()[0].ends_with('/'));

        let http_url = format!("http://{host}.example.org/{path}");
        prop_assert!(RelaySinks::new([http_url]).is_err());
    }
}

#[test]
fn announcement_and_relay_constants_are_positive_and_valid() {
    assert!(MAX_LIFETIME_SECONDS > 0);
    assert!(MAX_NAME_CHARS > 0);
    assert!(MAX_TAGS > 0);
    assert!(max_signed_announcement_bytes() < MAX_DNS_PACKET_BYTES);
    let default_sinks = RelaySinks::new([DEVELOPING_TODAY_RELAY])
        .expect("default relay URL must be valid");
    assert_eq!(default_sinks.bases().len(), 1);
}
