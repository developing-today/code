//! Cross-module property-based invariants across `announcement`,
//! `announcement_pkarr`, and `announcement_relay` (Run 12).
//!
//! Verifies:
//! 1. `Publisher::publish` -> `PkarrItem::to_relay_payload` ->
//!    `announcement_pkarr::resolve` end-to-end roundtrip, monotonic `seq`,
//!    expiry enforcement (`now >= expires_at`), wrong-key refusal, and
//!    single-bit tamper rejection.
//! 2. Exact `dns_packet_len` accounting and 255-byte TXT chunking roundtrip
//!    up to `max_signed_announcement_bytes()`, failing closed on empty or
//!    oversized payloads.
//! 3. `RelaySinks` URL normalization/dedup validation, `PublishReport`
//!    (`succeeded` / `contested`), and `RelaySinks::fetch` selecting the
//!    highest valid `seq` while skipping corrupted or unreachable relays.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeMap;

use anyhow::{Result, bail};
use ed25519_dalek::SigningKey;
use id_sync::announcement::{
    Announcement, MAX_LIFETIME_SECONDS, Occupancy, Subject, Visibility,
};
use id_sync::announcement_pkarr::{
    MAX_DNS_PACKET_BYTES, PkarrItem, Publisher, announcement_records, dns_packet, dns_packet_len,
    max_signed_announcement_bytes, resolve, z32_encode,
};
use id_sync::announcement_relay::{RelaySinks, SinkOutcome};
use id_sync::bridge_http::{BridgeHttp, HttpRequest, HttpResponse};
use proptest::prelude::*;

struct MockRelayHttp {
    put_status: BTreeMap<String, Option<u16>>,
    get_payloads: BTreeMap<String, Option<(u16, Vec<u8>)>>,
}

impl BridgeHttp for MockRelayHttp {
    async fn request(&mut self, request: HttpRequest) -> Result<HttpResponse> {
        match request.method.as_str() {
            "PUT" => match self.put_status.get(&request.url).copied().flatten() {
                Some(status) => Ok(HttpResponse {
                    status,
                    headers: Vec::new(),
                    body: Vec::new(),
                }),
                None => bail!("mock transport unreachable"),
            },
            "GET" => match self.get_payloads.get(&request.url).cloned().flatten() {
                Some((status, body)) => Ok(HttpResponse {
                    status,
                    headers: Vec::new(),
                    body,
                }),
                None => bail!("mock transport unreachable"),
            },
            other => bail!("unexpected HTTP method {other}"),
        }
    }
}

fn make_announcement(
    world_id: [u8; 32],
    mut node_id: [u8; 32],
    name: String,
    description: String,
    occupancy_idx: u8,
    listed: bool,
) -> Announcement {
    if node_id == world_id {
        node_id[0] ^= 0x01;
    }
    let occupancy = match occupancy_idx % 3 {
        0 => Occupancy::HasRoom,
        1 => Occupancy::NearFull,
        _ => Occupancy::Full,
    };
    let visibility = if listed {
        Visibility::Listed
    } else {
        Visibility::Unlisted
    };
    Announcement {
        world_id,
        name,
        description,
        subject: Subject::Endpoint {
            node_id,
            relay: None,
        },
        occupancy,
        tags: vec!["audit".to_owned()],
        visibility,
        issued_at: 1,
        expires_at: 2,
        seq: 1,
        facts_hash: None,
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    #[test]
    fn prop_announcement_pkarr_publisher_resolve_and_tamper_invariants(
        seed in any::<[u8; 32]>(),
        wrong_seed in any::<[u8; 32]>(),
        node_id in any::<[u8; 32]>(),
        name in "[a-zA-Z0-9 -]{1,24}",
        description in "[a-zA-Z0-9 .,_-]{0,48}",
        lifetime in 60u64..=MAX_LIFETIME_SECONDS,
        now_secs in 1_700_000_000u64..1_800_000_000,
        occ in any::<u8>(),
        listed in any::<bool>(),
        flip_offset in 0usize..200,
    ) {
        let key = SigningKey::from_bytes(&seed);
        let world_key = key.verifying_key().to_bytes();
        let mut publisher = Publisher::new(key, lifetime).unwrap();
        prop_assert!(publisher.due(now_secs));

        let template = make_announcement(world_key, node_id, name, description, occ, listed);
        let now_us = now_secs * 1_000_000;
        let item1 = publisher.publish(&template, now_us).unwrap();
        let payload1 = item1.to_relay_payload();

        // Relay payload roundtrips structurally and resolves at now_secs.
        let parsed = PkarrItem::from_relay_payload(&payload1).unwrap();
        prop_assert_eq!(parsed, item1.clone());

        let resolved = resolve(&world_key, &payload1, now_secs).unwrap();
        prop_assert_eq!(resolved.announcement.world_id, world_key);
        prop_assert_eq!(resolved.announcement.seq, item1.timestamp_us);
        prop_assert_eq!(resolved.announcement.name, template.name.clone());

        // Expired at expires_at must fail closed.
        prop_assert!(resolve(&world_key, &payload1, resolved.announcement.expires_at).is_err());

        // Wrong world key must fail closed.
        let wrong_key = SigningKey::from_bytes(&wrong_seed).verifying_key().to_bytes();
        if wrong_key != world_key {
            prop_assert!(resolve(&wrong_key, &payload1, now_secs).is_err());
        }

        // Single-bit flip anywhere in the relay payload must fail closed.
        let mut tampered = payload1.clone();
        let idx = flip_offset % tampered.len();
        tampered[idx] ^= 0x01;
        prop_assert!(resolve(&world_key, &tampered, now_secs).is_err());

        // Publishing again at the same timestamp still strictly advances seq.
        let item2 = publisher.publish(&template, now_us).unwrap();
        prop_assert!(item2.timestamp_us > item1.timestamp_us);
    }

    #[test]
    fn prop_dns_packet_len_exact_and_txt_chunking_roundtrip(
        world_key in any::<[u8; 32]>(),
        payload_len in 1usize..=max_signed_announcement_bytes(),
        fill_byte in any::<u8>(),
    ) {
        let payload = vec![fill_byte; payload_len];
        let pkt = dns_packet(&world_key, &payload).unwrap();
        prop_assert_eq!(pkt.len(), dns_packet_len(payload_len));
        prop_assert!(pkt.len() <= MAX_DNS_PACKET_BYTES);

        let extracted = announcement_records(&pkt, &world_key).unwrap();
        prop_assert_eq!(extracted.len(), 1);
        prop_assert_eq!(&extracted[0], &payload);

        // Empty and over-budget payloads fail closed.
        prop_assert!(dns_packet(&world_key, &[]).is_err());
        let oversized = vec![fill_byte; max_signed_announcement_bytes() + 1];
        prop_assert!(dns_packet(&world_key, &oversized).is_err());
    }

    #[test]
    fn prop_relay_sinks_publish_report_and_fetch_picks_highest_seq(
        seed in any::<[u8; 32]>(),
        node_id in any::<[u8; 32]>(),
        now_secs in 1_700_000_000u64..1_800_000_000,
        status_a in prop::sample::select(vec![Some(200u16), Some(409), Some(500), None]),
        status_b in prop::sample::select(vec![Some(200u16), Some(409), Some(503), None]),
    ) {
        let key = SigningKey::from_bytes(&seed);
        let world_key = key.verifying_key().to_bytes();
        let z32 = z32_encode(&world_key);

        // Validation: trailing slash trimmed, duplicates and query/fragment rejected.
        let sinks = RelaySinks::new([
            "https://relay-a.example/pkarr/",
            "https://relay-b.example/pkarr",
            "https://relay-c.example/pkarr",
        ])
        .unwrap();
        prop_assert_eq!(&sinks.bases()[0], "https://relay-a.example/pkarr");
        prop_assert!(RelaySinks::new([
            "https://relay-a.example/pkarr",
            "https://relay-a.example/pkarr/",
        ])
        .is_err());
        prop_assert!(RelaySinks::new(["https://relay-a.example/pkarr?q=1"]).is_err());
        prop_assert!(RelaySinks::new(["ftp://relay-a.example/pkarr"]).is_err());

        let mut publisher = Publisher::new(key, 3600).unwrap();
        let template = make_announcement(
            world_key,
            node_id,
            "world-r12".to_owned(),
            "relay test".to_owned(),
            0,
            true,
        );
        let older = publisher.publish(&template, now_secs * 1_000_000).unwrap();
        let newer = publisher
            .publish(&template, now_secs * 1_000_000 + 10)
            .unwrap();
        let mut corrupt = newer.to_relay_payload();
        corrupt[0] ^= 0xff;

        let url_a = format!("https://relay-a.example/pkarr/{z32}");
        let url_b = format!("https://relay-b.example/pkarr/{z32}");
        let url_c = format!("https://relay-c.example/pkarr/{z32}");

        let mut put_status = BTreeMap::new();
        put_status.insert(url_a.clone(), status_a);
        put_status.insert(url_b.clone(), status_b);
        put_status.insert(url_c.clone(), None);

        let mut get_payloads = BTreeMap::new();
        get_payloads.insert(url_a, Some((200, older.to_relay_payload())));
        get_payloads.insert(url_b, Some((200, newer.to_relay_payload())));
        get_payloads.insert(url_c, Some((200, corrupt)));

        let mut http = MockRelayHttp {
            put_status,
            get_payloads,
        };

        let rt = tokio::runtime::Builder::new_current_thread()
            .build()
            .unwrap();

        let report = rt.block_on(sinks.publish(&mut http, &world_key, &newer));
        prop_assert_eq!(report.outcomes.len(), 3);
        let expect_succeeded = status_a == Some(200) || status_b == Some(200);
        let expect_contested = status_a == Some(409) || status_b == Some(409);
        prop_assert_eq!(report.succeeded(), expect_succeeded);
        prop_assert_eq!(report.contested(), expect_contested);
        prop_assert!(matches!(report.outcomes[2].1, SinkOutcome::Unreachable { .. }), "expected Unreachable");

        // Fetch skips the corrupted relay and returns the higher-seq valid announcement.
        let fetched = rt
            .block_on(sinks.fetch(&mut http, &world_key, now_secs))
            .unwrap();
        prop_assert_eq!(fetched.announcement.seq, newer.timestamp_us);
    }
}
