#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Cross-module property-based tests for `announcement_pkarr` and `admission`
//! (Run 56, Refs #4406).

use std::sync::{Arc, Mutex};

use ed25519_dalek::SigningKey;
use id_sync::admission::{BRIDGE_ADMISSION_DOMAIN, BridgeBatchAdmission, SYNC_DOMAIN};
use id_sync::announcement::{
    Announcement, Occupancy, SignedAnnouncement, Subject, Visibility,
};
use id_sync::announcement_pkarr::{
    DEFAULT_LIFETIME_SECONDS, MAX_DNS_PACKET_BYTES, PkarrItem, Publisher, RECORD_LABEL,
    announcement_records, dns_packet, dns_packet_len, max_signed_announcement_bytes, resolve,
    txt_packet, txt_records, z32_encode,
};
use id_sync::federation::slices::b02_key_revocation::RevocationRegistry;
use proptest::prelude::*;

fn arb_occupancy() -> impl Strategy<Value = Occupancy> {
    prop_oneof![
        Just(Occupancy::HasRoom),
        Just(Occupancy::NearFull),
        Just(Occupancy::Full),
    ]
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    #[test]
    fn prop_z32_encode_and_txt_packet_roundtrip_invariants(
        key_bytes in any::<[u8; 32]>(),
        payload in prop::collection::vec(any::<u8>(), 1..180),
    ) {
        let encoded = z32_encode(&key_bytes);
        // 32 bytes = 256 bits -> ceil(256 / 5) = 52 z-base-32 chars.
        prop_assert_eq!(encoded.len(), 52);
        prop_assert!(encoded.bytes().all(|b| b"ybndrfg8ejkmcpqxot1uwisza345h769".contains(&b)));

        let pkt = txt_packet(&key_bytes, RECORD_LABEL, &[&payload]).expect("txt_packet builds");
        prop_assert!(pkt.len() <= MAX_DNS_PACKET_BYTES);
        let recovered = txt_records(&pkt, &key_bytes, RECORD_LABEL).expect("txt_records decodes");
        prop_assert_eq!(recovered, vec![payload.clone()]);

        let ann_pkt = dns_packet(&key_bytes, &payload).expect("dns_packet builds");
        prop_assert_eq!(ann_pkt.len(), dns_packet_len(payload.len()));
        let recovered_ann = announcement_records(&ann_pkt, &key_bytes).expect("announcement_records");
        prop_assert_eq!(recovered_ann, vec![payload]);
    }

    #[test]
    fn prop_pkarr_item_sign_relay_roundtrip_resolve_and_publisher_heartbeat(
        world_seed in 1u8..220,
        issued_at in 1_000u64..100_000,
        seq in 1u64..1_000,
        occ in arb_occupancy(),
        name in "[A-Za-z0-9 ]{1,24}",
    ) {
        let trimmed = name.trim();
        prop_assume!(!trimmed.is_empty());

        let sk = SigningKey::from_bytes(&[world_seed; 32]);
        let world_id = sk.verifying_key().to_bytes();
        let ann = Announcement {
            world_id,
            name: trimmed.to_owned(),
            description: "pkarr proptest world".to_owned(),
            subject: Subject::Endpoint {
                node_id: SigningKey::from_bytes(&[world_seed.wrapping_add(111); 32])
                    .verifying_key()
                    .to_bytes(),
                relay: None,
            },
            occupancy: occ,
            tags: vec!["pkarr".to_owned()],
            visibility: Visibility::Listed,
            issued_at,
            expires_at: issued_at + DEFAULT_LIFETIME_SECONDS,
            seq,
            facts_hash: None,
        };

        let signed = SignedAnnouncement::sign(&sk, ann.clone()).expect("announcement signs");
        let signed_bytes = signed.to_bytes().unwrap();
        prop_assert!(signed_bytes.len() <= max_signed_announcement_bytes());

        let item = PkarrItem::sign(&sk, &signed).expect("PkarrItem signs");
        prop_assert!(item.verify(&world_id).is_ok());

        let relay_payload = item.to_relay_payload();
        let decoded = PkarrItem::from_relay_payload(&relay_payload).expect("relay payload decodes");
        prop_assert_eq!(decoded, item);

        let resolved = resolve(&world_id, &relay_payload, issued_at + 10).expect("resolve succeeds");
        prop_assert_eq!(resolved, signed);

        // Expired timestamp fails resolve.
        prop_assert!(resolve(&world_id, &relay_payload, issued_at + DEFAULT_LIFETIME_SECONDS).is_err());

        // Publisher heartbeat scheduling invariants.
        let mut publisher = Publisher::new(sk, DEFAULT_LIFETIME_SECONDS).expect("publisher builds");
        prop_assert!(publisher.heartbeat_seconds() > 0);
        prop_assert!(publisher.due(issued_at));
        let pub_item = publisher.publish(&ann, issued_at * 1_000_000).expect("publish succeeds");
        prop_assert!(pub_item.verify(&world_id).is_ok());
        prop_assert!(publisher.next_heartbeat_at().is_some());
    }

    #[test]
    fn prop_admission_domain_constants_and_bridge_memory_construction(
        binding_id in "[a-z0-9_-]{1,24}",
    ) {
        prop_assert_eq!(SYNC_DOMAIN, "id/sync");
        prop_assert_eq!(BRIDGE_ADMISSION_DOMAIN, "id/bridge-batch");

        let revocations = Arc::new(Mutex::new(RevocationRegistry::new()));
        let admission = BridgeBatchAdmission::memory(binding_id, revocations);
        let dbg_str = format!("{admission:?}");
        prop_assert!(dbg_str.contains("BridgeBatchAdmission"));
    }
}
