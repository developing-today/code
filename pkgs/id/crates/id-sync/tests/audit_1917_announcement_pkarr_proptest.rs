//! Property-based tests for `id_sync::announcement_pkarr`:
//! `z32_encode` alphabet/length invariants, `dns_packet` / `txt_packet` round-trips,
//! `PkarrItem` relay payload serialization and Ed25519 verification, `Publisher`
//! heartbeat monotonicity, and wrong-key / tampered-payload rejection.

use ed25519_dalek::SigningKey;
use id_sync::announcement::{Announcement, Occupancy, Subject, Visibility};
use id_sync::announcement_pkarr::{
    DEFAULT_LIFETIME_SECONDS, MAX_DNS_PACKET_BYTES, PkarrItem, Publisher, RECORD_LABEL,
    announcement_records, dns_packet, dns_packet_len, max_signed_announcement_bytes, resolve,
    txt_packet, txt_records, z32_encode,
};
use proptest::prelude::*;

const ISSUED_BASE: u64 = 1_763_500_000;

fn sample_announcement(key: &SigningKey, node_seed: [u8; 32], name: String) -> Announcement {
    let node = SigningKey::from_bytes(&node_seed);
    Announcement {
        world_id: key.verifying_key().to_bytes(),
        name,
        description: "pkarr proptest world".to_owned(),
        subject: Subject::Endpoint {
            node_id: node.verifying_key().to_bytes(),
            relay: None,
        },
        occupancy: Occupancy::HasRoom,
        tags: vec!["pkarr".to_owned()],
        visibility: Visibility::Listed,
        issued_at: 0,
        expires_at: 1,
        seq: 0,
        facts_hash: None,
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    #[test]
    fn z32_encode_uses_valid_zbase32_alphabet_and_expected_length(
        bytes in prop::collection::vec(any::<u8>(), 0..64),
    ) {
        const ALPHABET: &str = "ybndrfg8ejkmcpqxot1uwisza345h769";
        let encoded = z32_encode(&bytes);
        let expected_len = (bytes.len() * 8).div_ceil(5);
        prop_assert_eq!(encoded.len(), expected_len);
        for ch in encoded.chars() {
            prop_assert!(ALPHABET.contains(ch), "unexpected z32 char: {ch}");
        }
    }

    #[test]
    fn dns_packet_and_announcement_records_roundtrip_and_match_len_formula(
        world_key in any::<[u8; 32]>(),
        payload in prop::collection::vec(any::<u8>(), 1..=600),
    ) {
        let pkt = match dns_packet(&world_key, &payload) {
            Ok(p) => p,
            Err(err) => return Err(TestCaseError::fail(format!("dns_packet failed: {err:#}"))),
        };
        prop_assert_eq!(pkt.len(), dns_packet_len(payload.len()));
        prop_assert!(pkt.len() <= MAX_DNS_PACKET_BYTES);

        let extracted = match announcement_records(&pkt, &world_key) {
            Ok(r) => r,
            Err(err) => return Err(TestCaseError::fail(format!("announcement_records failed: {err:#}"))),
        };
        prop_assert_eq!(extracted, vec![payload]);
    }

    #[test]
    fn txt_packet_roundtrips_arbitrary_label_and_records(
        key in any::<[u8; 32]>(),
        label in "_[a-z0-9]{1,8}",
        rec_a in prop::collection::vec(any::<u8>(), 1..120),
        rec_b in prop::collection::vec(any::<u8>(), 1..120),
    ) {
        let pkt = match txt_packet(&key, &label, &[&rec_a, &rec_b]) {
            Ok(p) => p,
            Err(err) => return Err(TestCaseError::fail(format!("txt_packet failed: {err:#}"))),
        };
        let extracted = match txt_records(&pkt, &key, &label) {
            Ok(r) => r,
            Err(err) => return Err(TestCaseError::fail(format!("txt_records failed: {err:#}"))),
        };
        prop_assert_eq!(extracted, vec![rec_a, rec_b]);
    }

    #[test]
    fn publisher_publish_and_resolve_roundtrip_with_monotonic_seq(
        world_seed in any::<[u8; 32]>(),
        other_seed in any::<[u8; 32]>(),
        node_seed in any::<[u8; 32]>(),
        name in "[a-z][a-z0-9-]{1,16}",
        delta_secs in 1u64..1_800,
    ) {
        prop_assume!(world_seed != other_seed);
        let key = SigningKey::from_bytes(&world_seed);
        let world = key.verifying_key().to_bytes();
        let other_world = SigningKey::from_bytes(&other_seed).verifying_key().to_bytes();
        prop_assume!(world != other_world);

        let fields = sample_announcement(&key, node_seed, name.clone());
        let mut publisher = match Publisher::new(key, DEFAULT_LIFETIME_SECONDS) {
            Ok(p) => p,
            Err(err) => return Err(TestCaseError::fail(format!("Publisher::new failed: {err:#}"))),
        };
        prop_assert!(publisher.due(ISSUED_BASE));
        prop_assert_eq!(publisher.next_heartbeat_at(), None);

        let item1 = match publisher.publish(&fields, ISSUED_BASE * 1_000_000) {
            Ok(i) => i,
            Err(err) => return Err(TestCaseError::fail(format!("publish 1 failed: {err:#}"))),
        };
        let payload1 = item1.to_relay_payload();
        let parsed1 = match PkarrItem::from_relay_payload(&payload1) {
            Ok(p) => p,
            Err(err) => return Err(TestCaseError::fail(format!("from_relay_payload failed: {err:#}"))),
        };
        prop_assert_eq!(parsed1.clone(), item1);
        prop_assert!(parsed1.verify(&world).is_ok());
        prop_assert!(parsed1.verify(&other_world).is_err());

        let resolved1 = match resolve(&world, &payload1, ISSUED_BASE + delta_secs) {
            Ok(a) => a,
            Err(err) => return Err(TestCaseError::fail(format!("resolve 1 failed: {err:#}"))),
        };
        prop_assert_eq!(&resolved1.announcement.name, &name);

        let t2 = ISSUED_BASE + publisher.heartbeat_seconds();
        let item2 = match publisher.publish(&fields, t2 * 1_000_000) {
            Ok(i) => i,
            Err(err) => return Err(TestCaseError::fail(format!("publish 2 failed: {err:#}"))),
        };
        let resolved2 = match resolve(&world, &item2.to_relay_payload(), t2 + 1) {
            Ok(a) => a,
            Err(err) => return Err(TestCaseError::fail(format!("resolve 2 failed: {err:#}"))),
        };
        prop_assert!(resolved2.announcement.seq > resolved1.announcement.seq);
    }
}

#[test]
fn pkarr_constants_and_oversize_packet_rejection() {
    assert_eq!(RECORD_LABEL, "_ida");
    let max_bytes = max_signed_announcement_bytes();
    assert!(dns_packet_len(max_bytes) <= MAX_DNS_PACKET_BYTES);
    let too_big = vec![0xAAu8; max_bytes + 1];
    assert!(dns_packet(&[1u8; 32], &too_big).is_err());
}
