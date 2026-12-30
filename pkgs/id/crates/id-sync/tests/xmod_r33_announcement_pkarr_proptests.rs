//! Property-based tests for `announcement` and `announcement_pkarr`
//! (Run 33, Rank 3 `6b0f0014f1d4dee6`).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ed25519_dalek::SigningKey;
use id_sync::announcement::{
    Announcement, MAX_LIFETIME_SECONDS, MAX_NAME_CHARS, MAX_TAGS, Occupancy, SignedAnnouncement,
    Subject, Visibility,
};
use id_sync::announcement_pkarr::{
    DEFAULT_LIFETIME_SECONDS, MAX_DNS_PACKET_BYTES, PkarrItem, Publisher, announcement_records,
    dns_packet, dns_packet_len, max_signed_announcement_bytes, resolve, txt_packet, txt_records,
    z32_encode,
};
use proptest::prelude::*;

const BASE_NOW: u64 = 1_763_500_000;

fn valid_announcement(
    key: &SigningKey,
    name: &str,
    seq: u64,
    issued_at: u64,
    ttl: u64,
) -> Announcement {
    Announcement {
        world_id: key.verifying_key().to_bytes(),
        name: name.to_owned(),
        description: "desc".to_owned(),
        subject: Subject::Endpoint {
            node_id: [4u8; 32],
            relay: Some("https://relay.example".to_owned()),
        },
        occupancy: Occupancy::HasRoom,
        tags: vec!["coop".to_owned()],
        visibility: Visibility::Listed,
        issued_at,
        expires_at: issued_at + ttl,
        seq,
        facts_hash: None,
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    #[test]
    fn announcement_sign_round_trip_and_monotonic_accepts_after(
        key_seed in any::<[u8; 32]>(),
        name in "[A-Za-z0-9 _-]{1,32}",
        seq1 in 1u64..1000u64,
        delta in 1u64..100u64,
        ttl in 60u64..MAX_LIFETIME_SECONDS,
    ) {
        let key = SigningKey::from_bytes(&key_seed);
        let a1 = valid_announcement(&key, &name, seq1, BASE_NOW, ttl);
        prop_assert!(a1.validate().is_ok());
        prop_assert!(a1.validate_at(BASE_NOW).is_ok());
        prop_assert!(a1.validate_at(BASE_NOW + ttl + 1).is_err());

        let signed = SignedAnnouncement::sign(&key, a1.clone()).expect("announcement signs");
        prop_assert!(signed.verify().is_ok());
        prop_assert!(signed.verify_at(BASE_NOW).is_ok());

        let bytes = signed.to_bytes().expect("announcement serializes");
        let decoded = SignedAnnouncement::from_bytes(&bytes).expect("announcement deserializes");
        prop_assert_eq!(decoded.announcement, a1.clone());

        // Higher seq is accepted after previous; equal or lower seq is refused.
        let a2 = valid_announcement(&key, &name, seq1 + delta, BASE_NOW + 10, ttl);
        prop_assert!(a2.accepts_after(Some(&a1)).is_ok());
        prop_assert!(a1.accepts_after(Some(&a2)).is_err());
    }

    #[test]
    fn announcement_validation_enforces_name_tags_and_lifetime_bounds(
        key_seed in any::<[u8; 32]>(),
        extra in 1usize..16usize,
    ) {
        let key = SigningKey::from_bytes(&key_seed);

        let long_name = "x".repeat(MAX_NAME_CHARS + extra);
        let bad_name = valid_announcement(&key, &long_name, 1, BASE_NOW, 3_600);
        prop_assert!(bad_name.validate().is_err());

        let mut too_many_tags = valid_announcement(&key, "Ok", 1, BASE_NOW, 3_600);
        too_many_tags.tags = (0..MAX_TAGS + extra).map(|i| format!("t{i}")).collect();
        prop_assert!(too_many_tags.validate().is_err());

        let too_long_ttl = valid_announcement(&key, "Ok", 1, BASE_NOW, MAX_LIFETIME_SECONDS + 1);
        prop_assert!(too_long_ttl.validate().is_err());
    }

    #[test]
    fn pkarr_z32_dns_packet_and_relay_payload_round_trip(
        key_seed in any::<[u8; 32]>(),
        name in "[A-Za-z0-9]{1,24}",
        seq in 1u64..500u64,
    ) {
        let key = SigningKey::from_bytes(&key_seed);
        let world_key = key.verifying_key().to_bytes();

        // z32 encoding of a 32-byte key is always 52 lowercase z-base-32 chars.
        let z = z32_encode(&world_key);
        prop_assert_eq!(z.len(), 52);

        let ann = valid_announcement(&key, &name, seq, BASE_NOW, DEFAULT_LIFETIME_SECONDS);
        let signed = SignedAnnouncement::sign(&key, ann).expect("signs");
        let signed_bytes = signed.to_bytes().expect("encodes");
        prop_assert!(signed_bytes.len() <= max_signed_announcement_bytes());

        let pkt = dns_packet(&world_key, &signed_bytes).expect("dns packet builds");
        prop_assert_eq!(pkt.len(), dns_packet_len(signed_bytes.len()));
        prop_assert!(pkt.len() <= MAX_DNS_PACKET_BYTES);

        let recs = announcement_records(&pkt, &world_key).expect("dns packet parses");
        prop_assert_eq!(recs, vec![signed_bytes.clone()]);

        let item = PkarrItem::sign(&key, &signed).expect("pkarr item signs");
        prop_assert!(item.verify(&world_key).is_ok());

        let wire = item.to_relay_payload();
        let decoded_item = PkarrItem::from_relay_payload(&wire).expect("relay payload decodes");
        prop_assert_eq!(decoded_item, item);

        let resolved = resolve(&world_key, &wire, BASE_NOW + 10).expect("resolve succeeds");
        prop_assert_eq!(resolved.announcement.seq, seq);
        prop_assert_eq!(resolved.announcement.name, name);
    }

    #[test]
    fn pkarr_txt_packet_round_trip_and_publisher_heartbeat(
        key_seed in any::<[u8; 32]>(),
        payload in prop::collection::vec(any::<u8>(), 1..128),
    ) {
        let key = SigningKey::from_bytes(&key_seed);
        let wk = key.verifying_key().to_bytes();

        let pkt = txt_packet(&wk, "_facts", &[&payload]).expect("txt packet builds");
        let out = txt_records(&pkt, &wk, "_facts").expect("txt records decode");
        prop_assert_eq!(out, vec![payload]);

        let mut pub_state = Publisher::new(key.clone(), DEFAULT_LIFETIME_SECONDS)
            .expect("publisher constructs");
        prop_assert!(pub_state.heartbeat_seconds() > 0);
        prop_assert!(pub_state.due(BASE_NOW));
        prop_assert!(pub_state.next_heartbeat_at().is_none());

        let fields = valid_announcement(&key, "Harbor", 1, BASE_NOW, DEFAULT_LIFETIME_SECONDS);
        let item = pub_state.publish(&fields, BASE_NOW * 1_000_000).expect("publish succeeds");
        prop_assert!(item.verify(&wk).is_ok());
        prop_assert!(pub_state.next_heartbeat_at().is_some());
    }
}
