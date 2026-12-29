//! Cross-module property-based tests for `announcement`, `announcement_pkarr`,
//! and `announcement_relay`.
//!
//! Run tag: 20261222-211318 (Rank 3, hash prefix 813120caf7ac).

use ed25519_dalek::SigningKey;
use id_sync::announcement::{
    Announcement, MAX_LIFETIME_SECONDS, MAX_PACKET_BYTES, Occupancy, SignedAnnouncement, Subject,
    Visibility,
};
use id_sync::announcement_pkarr::{
    DHT_RETENTION_SECONDS, PkarrItem, Publisher, resolve, z32_encode,
};
use id_sync::announcement_relay::{PublishReport, RelaySinks, SinkOutcome};
use proptest::prelude::*;

fn make_announcement(
    world_id: [u8; 32],
    node_id: [u8; 32],
    name: String,
    issued_at: u64,
    lifetime: u64,
    seq: u64,
) -> Announcement {
    Announcement {
        world_id,
        name,
        description: "proptest world".to_owned(),
        subject: Subject::Endpoint {
            node_id,
            relay: Some("https://relay.example.com".to_owned()),
        },
        occupancy: Occupancy::HasRoom,
        tags: vec!["rust".to_owned()],
        visibility: Visibility::Listed,
        issued_at,
        expires_at: issued_at.saturating_add(lifetime),
        seq,
        facts_hash: None,
    }
}

proptest! {
    #[test]
    fn prop_announcement_sign_verify_cbor_roundtrip_and_seq_order(
        seed_world in any::<[u8; 32]>(),
        seed_other in any::<[u8; 32]>(),
        node_id in any::<[u8; 32]>(),
        name in "[a-zA-Z0-9 _-]{1,32}",
        issued_at in 1_000u64..1_000_000u64,
        lifetime in 1u64..=MAX_LIFETIME_SECONDS,
        seq in 1u64..1_000_000u64,
        flip_idx in 0usize..64usize,
    ) {
        prop_assume!(seed_world != seed_other);
        let sk = SigningKey::from_bytes(&seed_world);
        let world_id = sk.verifying_key().to_bytes();
        let sk_other = SigningKey::from_bytes(&seed_other);

        let ann = make_announcement(world_id, node_id, name, issued_at, lifetime, seq);
        // Signing under the wrong key must be refused.
        prop_assert!(SignedAnnouncement::sign(&sk_other, ann.clone()).is_err());

        let signed = SignedAnnouncement::sign(&sk, ann.clone());
        prop_assert!(signed.is_ok());
        if let Ok(signed) = signed {
            prop_assert!(signed.verify().is_ok());
            prop_assert!(signed.verify_at(issued_at).is_ok());
            prop_assert!(signed.verify_at(ann.expires_at).is_err());

            let bytes = signed.to_bytes();
            prop_assert!(bytes.is_ok());
            if let Ok(bytes) = bytes {
                prop_assert!(bytes.len() <= MAX_PACKET_BYTES);
                let decoded = SignedAnnouncement::from_bytes(&bytes);
                prop_assert!(decoded.is_ok());
                if let Ok(decoded) = decoded {
                    prop_assert_eq!(decoded, signed.clone());
                }
            }

            // Flipping any signature bit must fail verification.
            let mut tampered = signed.clone();
            tampered.signature[flip_idx] ^= 0x01;
            prop_assert!(tampered.verify().is_err());

            // accepts_after enforces strict monotonic seq for the same world_id.
            let mut newer = ann.clone();
            newer.seq = seq.saturating_add(1);
            prop_assert!(newer.accepts_after(Some(&ann)).is_ok());
            prop_assert!(ann.accepts_after(Some(&ann)).is_err());
        }
    }

    #[test]
    fn prop_pkarr_z32_item_payload_roundtrip_and_resolve(
        seed_world in any::<[u8; 32]>(),
        seed_wrong in any::<[u8; 32]>(),
        node_seed in any::<[u8; 32]>(),
        issued_at in 1_000u64..1_000_000u64,
        lifetime in 60u64..=3600u64,
        seq in 1u64..1_000_000u64,
    ) {
        prop_assume!(seed_world != seed_wrong && seed_world != node_seed);
        let sk = SigningKey::from_bytes(&seed_world);
        let world_key = sk.verifying_key().to_bytes();
        let wrong_key = SigningKey::from_bytes(&seed_wrong).verifying_key().to_bytes();
        let node_id = SigningKey::from_bytes(&node_seed).verifying_key().to_bytes();

        // z32_encode of a 32-byte key is always 52 valid z-base-32 characters.
        let z32 = z32_encode(&world_key);
        prop_assert_eq!(z32.len(), 52);
        prop_assert!(z32.chars().all(|c| "ybndrfg8ejkmcpqxot1uwisza345h769".contains(c)));

        let ann = make_announcement(world_key, node_id, "pkarr-world".to_owned(), issued_at, lifetime, seq);
        let signed = SignedAnnouncement::sign(&sk, ann.clone());
        prop_assert!(signed.is_ok());
        if let Ok(signed) = signed {
            let item = PkarrItem::sign(&sk, &signed);
            prop_assert!(item.is_ok());
            if let Ok(item) = item {
                prop_assert!(item.verify(&world_key).is_ok());
                prop_assert!(item.verify(&wrong_key).is_err());

                let payload = item.to_relay_payload();
                let parsed = PkarrItem::from_relay_payload(&payload);
                prop_assert!(parsed.is_ok());
                if let Ok(parsed) = parsed {
                    prop_assert_eq!(parsed, item);
                }

                // resolve recovers exact SignedAnnouncement while unexpired, fails on expiry or wrong key.
                let resolved = resolve(&world_key, &payload, issued_at);
                prop_assert!(resolved.is_ok());
                if let Ok(resolved) = resolved {
                    prop_assert_eq!(resolved, signed);
                }
                prop_assert!(resolve(&world_key, &payload, ann.expires_at).is_err());
                prop_assert!(resolve(&wrong_key, &payload, issued_at).is_err());
            }
        }
    }

    #[test]
    fn prop_publisher_monotonic_seq_and_heartbeat_invariants(
        seed_world in any::<[u8; 32]>(),
        node_seed in any::<[u8; 32]>(),
        lifetime in 1u64..=MAX_LIFETIME_SECONDS,
        now_us in 1_000_000u64..1_000_000_000_000u64,
    ) {
        prop_assume!(seed_world != node_seed);
        let sk = SigningKey::from_bytes(&seed_world);
        let world_key = sk.verifying_key().to_bytes();
        let node_id = SigningKey::from_bytes(&node_seed).verifying_key().to_bytes();

        // Out-of-range lifetimes are rejected.
        prop_assert!(Publisher::new(sk.clone(), 0).is_err());
        prop_assert!(Publisher::new(sk.clone(), MAX_LIFETIME_SECONDS + 1).is_err());

        let pub_res = Publisher::new(sk, lifetime);
        prop_assert!(pub_res.is_ok());
        if let Ok(mut publisher) = pub_res {
            let hb = publisher.heartbeat_seconds();
            prop_assert!(hb >= 1);
            prop_assert!(hb <= DHT_RETENTION_SECONDS / 2);
            prop_assert!(publisher.due(now_us / 1_000_000));
            prop_assert_eq!(publisher.next_heartbeat_at(), None);

            let template = make_announcement(world_key, node_id, "pub-world".to_owned(), 0, lifetime, 0);
            let first = publisher.publish(&template, now_us);
            prop_assert!(first.is_ok());
            let second = publisher.publish(&template, now_us);
            prop_assert!(second.is_ok());

            if let (Ok(item1), Ok(item2)) = (first, second) {
                prop_assert!(item2.timestamp_us > item1.timestamp_us);
                if let Some(next_at) = publisher.next_heartbeat_at() {
                    prop_assert!(publisher.due(next_at));
                    if next_at > 0 {
                        prop_assert!(!publisher.due(next_at - 1));
                    }
                }
            }
        }
    }

    #[test]
    fn prop_relay_sinks_normalization_and_publish_report_semantics(
        host1 in "[a-z]{3,10}",
        host2 in "[a-z]{3,10}",
        slashes in 0usize..4usize,
        has_accepted in any::<bool>(),
        has_stale in any::<bool>(),
        refused_status in 400u16..599u16,
    ) {
        prop_assume!(host1 != host2 && refused_status != 409);
        let trail = "/".repeat(slashes);
        let u1 = format!("https://{host1}.example.com/pkarr{trail}");
        let u2 = format!("http://{host2}.example.com/pkarr");

        let sinks = RelaySinks::new([u1.clone(), u2.clone()]);
        prop_assert!(sinks.is_ok());
        if let Ok(sinks) = sinks {
            prop_assert_eq!(
                sinks.bases(),
                &[
                    format!("https://{host1}.example.com/pkarr"),
                    format!("http://{host2}.example.com/pkarr"),
                ]
            );
        }

        // Duplicate (even with trailing slash differences) and malformed URLs are rejected.
        prop_assert!(RelaySinks::new([u1.clone(), format!("https://{host1}.example.com/pkarr")]).is_err(), "expected Err");
        prop_assert!(RelaySinks::new([format!("ftp://{host1}.example.com/pkarr")]).is_err(), "expected Err");
        prop_assert!(RelaySinks::new([format!("https://{host1}.example.com/pkarr?x=1")]).is_err(), "expected Err");
        prop_assert!(RelaySinks::new([format!("https://{host1}.example.com/pkarr#frag")]).is_err(), "expected Err");

        // PublishReport::succeeded and contested reflect exact presence of Accepted / Stale.
        let mut outcomes = vec![(
            u2,
            SinkOutcome::Refused {
                status: refused_status,
                message: "err".to_owned(),
            },
        )];
        if has_accepted {
            outcomes.push(("https://a.example.com".to_owned(), SinkOutcome::Accepted));
        }
        if has_stale {
            outcomes.push(("https://b.example.com".to_owned(), SinkOutcome::Stale));
        }
        let report = PublishReport { outcomes };
        prop_assert_eq!(report.succeeded(), has_accepted);
        prop_assert_eq!(report.contested(), has_stale);
    }
}
