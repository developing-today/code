//! Cross-module property-based tests for `id-sync` discovery/pkarr modules:
//! `announcement`, `announcement_pkarr`, and `world_facts_pkarr`.
//!
//! Run `20261223-001138` (Rank 2 seeded slice).

use ed25519_dalek::SigningKey;
use id_sync::announcement::{
    Announcement, MAX_LIFETIME_SECONDS, MAX_NAME_CHARS, Occupancy, SignedAnnouncement, Subject,
    Visibility,
};
use id_sync::announcement_pkarr::{
    DEFAULT_LIFETIME_SECONDS, PkarrItem, Publisher, announcement_records, dns_packet,
    dns_packet_len, resolve, z32_encode,
};
use id_sync::world_facts_pkarr::{resolve_facts, resolve_with_facts};
use proptest::prelude::*;

fn build_announcement(
    world_id: [u8; 32],
    name: String,
    description: String,
    issued_at: u64,
    lifetime: u64,
    seq: u64,
) -> Announcement {
    Announcement {
        world_id,
        name,
        description,
        subject: Subject::Endpoint {
            node_id: {
                let mut e = world_id;
                e[0] ^= 1;
                e
            },
            relay: None,
        },
        occupancy: Occupancy::HasRoom,
        tags: vec!["roc".to_owned()],
        visibility: Visibility::Listed,
        issued_at,
        expires_at: issued_at + lifetime,
        seq,
        facts_hash: None,
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    /// `announcement`: Signing, wire serialization, verification, monotonicity
    /// (`accepts_after`), and bounds (`MAX_LIFETIME_SECONDS`, `MAX_NAME_CHARS`)
    /// hold across arbitrary valid inputs.
    #[test]
    fn prop_announcement_sign_roundtrip_monotonic_seq_and_bounds(
        seed in any::<[u8; 32]>(),
        name in "[A-Za-z0-9 _-]{1,32}",
        desc in "[A-Za-z0-9 _.-]{1,64}",
        issued_at in 1_000u64..1_000_000,
        lifetime in 60u64..=MAX_LIFETIME_SECONDS,
        seq in 1u64..10_000,
    ) {
        let sk = SigningKey::from_bytes(&seed);
        let pk = sk.verifying_key().to_bytes();

        let ann = build_announcement(pk, name, desc, issued_at, lifetime, seq);
        let signed = match SignedAnnouncement::sign(&sk, ann.clone()) {
            Ok(s) => s,
            Err(err) => return Err(TestCaseError::fail(format!("sign failed: {err}"))),
        };
        prop_assert!(signed.verify().is_ok());
        prop_assert!(signed.verify_at(issued_at).is_ok());
        prop_assert!(signed.verify_at(issued_at + lifetime + 1).is_err());

        let bytes = match signed.to_bytes() {
            Ok(b) => b,
            Err(err) => return Err(TestCaseError::fail(format!("to_bytes failed: {err}"))),
        };
        let decoded = match SignedAnnouncement::from_bytes(&bytes) {
            Ok(d) => d,
            Err(err) => return Err(TestCaseError::fail(format!("from_bytes failed: {err}"))),
        };
        prop_assert!(decoded.verify().is_ok());
        prop_assert_eq!(decoded.announcement.seq, seq);
        prop_assert_eq!(decoded.announcement.world_id, pk);

        // Monotonic seq guard: equal or lower seq rejected; higher seq accepted.
        prop_assert!(ann.accepts_after(Some(&ann)).is_err());
        let mut next = ann.clone();
        next.seq = seq + 1;
        prop_assert!(next.accepts_after(Some(&ann)).is_ok());

        // Over-long name and over-long lifetime fail validation.
        let mut bad_name = ann.clone();
        bad_name.name = "x".repeat(MAX_NAME_CHARS + 1);
        prop_assert!(bad_name.validate().is_err());

        let mut bad_life = ann;
        bad_life.expires_at = issued_at + MAX_LIFETIME_SECONDS + 1;
        prop_assert!(bad_life.validate().is_err());
    }

    /// `announcement_pkarr` + `world_facts_pkarr`: `z32_encode` produces 52-char
    /// keys, `dns_packet` matches `dns_packet_len`, `PkarrItem` relay payload
    /// round-trips and verifies, `resolve` and `resolve_with_facts` recover the
    /// announcement cleanly, and tampering with any relay byte fails verification.
    #[test]
    fn prop_pkarr_dns_relay_resolve_and_facts_roundtrip(
        seed in any::<[u8; 32]>(),
        name in "[A-Za-z0-9_-]{1,24}",
        issued_at in 10_000u64..1_000_000,
        seq in 1u64..10_000,
        flip_offset in 0usize..64,
    ) {
        let sk = SigningKey::from_bytes(&seed);
        let pk = sk.verifying_key().to_bytes();

        // 32 bytes = 256 bits -> ceil(256 / 5) = 52 z-base-32 chars.
        let z32 = z32_encode(&pk);
        prop_assert_eq!(z32.len(), 52);

        let ann = build_announcement(
            pk,
            name,
            "Pkarr test world".to_owned(),
            issued_at,
            DEFAULT_LIFETIME_SECONDS,
            seq,
        );
        let signed = match SignedAnnouncement::sign(&sk, ann) {
            Ok(s) => s,
            Err(err) => return Err(TestCaseError::fail(format!("sign failed: {err}"))),
        };
        let signed_bytes = match signed.to_bytes() {
            Ok(b) => b,
            Err(err) => return Err(TestCaseError::fail(format!("to_bytes failed: {err}"))),
        };

        let dns = match dns_packet(&pk, &signed_bytes) {
            Ok(d) => d,
            Err(err) => return Err(TestCaseError::fail(format!("dns_packet failed: {err}"))),
        };
        prop_assert_eq!(dns.len(), dns_packet_len(signed_bytes.len()));

        let recs = match announcement_records(&dns, &pk) {
            Ok(r) => r,
            Err(err) => return Err(TestCaseError::fail(format!("announcement_records failed: {err}"))),
        };
        prop_assert_eq!(recs.len(), 1);
        prop_assert_eq!(recs[0].as_slice(), signed_bytes.as_slice());

        let item = match PkarrItem::sign(&sk, &signed) {
            Ok(i) => i,
            Err(err) => return Err(TestCaseError::fail(format!("PkarrItem::sign failed: {err}"))),
        };
        prop_assert!(item.verify(&pk).is_ok());

        let relay_payload = item.to_relay_payload();
        let parsed = match PkarrItem::from_relay_payload(&relay_payload) {
            Ok(p) => p,
            Err(err) => return Err(TestCaseError::fail(format!("from_relay_payload failed: {err}"))),
        };
        prop_assert!(parsed.verify(&pk).is_ok());
        prop_assert_eq!(parsed.timestamp_us, item.timestamp_us);

        let resolved = match resolve(&pk, &relay_payload, issued_at) {
            Ok(r) => r,
            Err(err) => return Err(TestCaseError::fail(format!("resolve failed: {err}"))),
        };
        prop_assert_eq!(resolved.announcement.seq, seq);

        // Announcement-only packet has no facts record in world_facts_pkarr.
        let facts_only = match resolve_facts(&pk, &relay_payload) {
            Ok(f) => f,
            Err(err) => return Err(TestCaseError::fail(format!("resolve_facts failed: {err}"))),
        };
        prop_assert!(facts_only.is_none());

        let (resolved2, facts2) = match resolve_with_facts(&pk, &relay_payload, issued_at) {
            Ok(pair) => pair,
            Err(err) => return Err(TestCaseError::fail(format!("resolve_with_facts failed: {err}"))),
        };
        prop_assert_eq!(resolved2.announcement.seq, seq);
        prop_assert!(facts2.is_none());

        // Flipping a byte in the signature region (first 64 bytes) fails verification.
        let mut tampered = relay_payload;
        tampered[flip_offset] ^= 0xFF;
        prop_assert!(resolve(&pk, &tampered, issued_at).is_err());
    }

    /// `announcement_pkarr::Publisher`: Consecutive publishes produce strictly
    /// monotonic `timestamp_us` values and schedule a future heartbeat.
    #[test]
    fn prop_pkarr_publisher_monotonic_timestamps_and_heartbeat(
        seed in any::<[u8; 32]>(),
        now_s in 10_000u64..1_000_000,
    ) {
        let sk = SigningKey::from_bytes(&seed);
        let pk = sk.verifying_key().to_bytes();

        let mut pub_state = match Publisher::new(sk, DEFAULT_LIFETIME_SECONDS) {
            Ok(p) => p,
            Err(err) => return Err(TestCaseError::fail(format!("Publisher::new failed: {err}"))),
        };
        prop_assert!(pub_state.due(now_s));

        let ann = build_announcement(
            pk,
            "Pulse World".to_owned(),
            "Heartbeat test".to_owned(),
            now_s,
            DEFAULT_LIFETIME_SECONDS,
            1,
        );
        let now_us = now_s * 1_000_000;
        let item1 = match pub_state.publish(&ann, now_us) {
            Ok(i) => i,
            Err(err) => return Err(TestCaseError::fail(format!("publish 1 failed: {err}"))),
        };
        // Even if the clock does not advance, the second publish advances timestamp_us.
        let item2 = match pub_state.publish(&ann, now_us) {
            Ok(i) => i,
            Err(err) => return Err(TestCaseError::fail(format!("publish 2 failed: {err}"))),
        };
        prop_assert!(item2.timestamp_us > item1.timestamp_us);
        prop_assert!(pub_state.next_heartbeat_at().is_some());
        prop_assert!(!pub_state.due(now_s));
        let hb = pub_state.heartbeat_seconds();
        prop_assert!(pub_state.due(now_s + hb + 1));
    }
}
