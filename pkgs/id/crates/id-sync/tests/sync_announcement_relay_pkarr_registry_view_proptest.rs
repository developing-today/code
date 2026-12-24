//! Cross-module property-based tests for `announcement`,
//! `announcement_pkarr`, `announcement_relay`, `registry`, and
//! `registry_view` (`Refs #10705`, `Refs #10706`, `Refs #18468`,
//! `Refs #18843`, `Refs #4406`, `Refs #20785`).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ed25519_dalek::SigningKey;
use id_sync::announcement::{
    Announcement, Occupancy, SignedAnnouncement, Subject, Visibility,
};
use id_sync::announcement_pkarr::{PkarrItem, resolve as resolve_pkarr, z32_encode};
use id_sync::announcement_relay::{PublishReport, RelaySinks, SinkOutcome};
use id_sync::registry::Registry;
use id_sync::registry_view::{
    DetailError, RegistryFilter, SHORT_ID_CHARS, detail, normalized_name, query,
};
use proptest::prelude::*;

fn key_from_seed(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

fn arb_occupancy() -> impl Strategy<Value = Occupancy> {
    prop_oneof![
        Just(Occupancy::HasRoom),
        Just(Occupancy::NearFull),
        Just(Occupancy::Full),
    ]
}

fn make_announcement(
    sk: &SigningKey,
    name: String,
    description: String,
    tags: Vec<String>,
    occupancy: Occupancy,
    now: u64,
    seq: u64,
) -> Announcement {
    let world_id = sk.verifying_key().to_bytes();
    Announcement {
        world_id,
        name,
        description,
        subject: Subject::Endpoint {
            node_id: world_id,
            relay: Some("https://relay.example.com".to_owned()),
        },
        occupancy,
        tags,
        visibility: Visibility::Listed,
        issued_at: now,
        expires_at: now + 3_600,
        seq,
        facts_hash: None,
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    #[test]
    fn announcement_pkarr_roundtrip_and_tamper_rejection(
        seed in 1u8..=200u8,
        name in "[a-zA-Z0-9 _-]{1,24}",
        description in "[a-zA-Z0-9 ._-]{0,48}",
        tag in "[a-z0-9-]{1,12}",
        occupancy in arb_occupancy(),
        seq in 1u64..10_000u64,
        now in 1_000_000u64..2_000_000u64,
        flip_offset in 0usize..64usize,
    ) {
        let sk = key_from_seed(seed);
        let world_key = sk.verifying_key().to_bytes();
        // z32 encoding of a 32-byte Ed25519 key is always 52 characters and deterministic.
        let z32 = z32_encode(&world_key);
        prop_assert_eq!(z32.len(), 52);
        prop_assert_eq!(z32, z32_encode(&world_key));

        let ann = make_announcement(&sk, name, description, vec![tag], occupancy, now, seq);
        let signed = SignedAnnouncement::sign(&sk, ann).unwrap();
        let item = PkarrItem::sign(&sk, &signed).unwrap();
        let relay_payload = item.to_relay_payload();

        let decoded_item = PkarrItem::from_relay_payload(&relay_payload).unwrap();
        prop_assert!(decoded_item.verify(&world_key).is_ok());

        let resolved = resolve_pkarr(&world_key, &relay_payload, now + 10).unwrap();
        prop_assert_eq!(resolved.announcement, signed.announcement);

        // Flipping any byte in the signature/timestamp prefix fails closed.
        let mut tampered = relay_payload;
        let idx = flip_offset % tampered.len();
        tampered[idx] ^= 0x01;
        prop_assert!(resolve_pkarr(&world_key, &tampered, now + 10).is_err());
    }

    #[test]
    fn announcement_relay_sinks_and_report_invariants(
        host in "[a-z0-9]{2,12}",
        ok_count in 0usize..=3usize,
        err_count in 0usize..=3usize,
    ) {
        let url = format!("https://{host}.example.com/pkarr");
        let sinks = RelaySinks::new([url.as_str()]).unwrap();
        prop_assert_eq!(sinks.bases().len(), 1);

        // Production RelaySinks::new rejects a base listed twice
        // (announcement_relay.rs:108 "is listed twice").
        prop_assert!(RelaySinks::new([url.as_str(), url.as_str()]).is_err());

        // Plain HTTP is accepted: production accepts http or https URLs
        // (announcement_relay.rs:94-96).
        let bad = format!("http://{host}.example.com/pkarr");
        prop_assert!(RelaySinks::new([bad.as_str()]).is_ok());

        let mut outcomes = Vec::new();
        for i in 0..ok_count {
            outcomes.push((format!("https://ok{i}.example.com"), SinkOutcome::Accepted));
        }
        for i in 0..err_count {
            outcomes.push((
                format!("https://err{i}.example.com"),
                SinkOutcome::Unreachable { error: "offline".to_owned() },
            ));
        }
        let report = PublishReport { outcomes };
        prop_assert_eq!(report.succeeded(), ok_count > 0);
        prop_assert!(!report.contested());
    }

    #[test]
    fn registry_to_registry_view_query_filter_and_detail_invariants(
        world_seed in 1u8..=100u8,
        reg_seed in 101u8..=200u8,
        name in "[a-zA-Z0-9]{3,16}",
        tag in "[a-z]{3,10}",
        occupancy in arb_occupancy(),
        now in 1_000_000u64..2_000_000u64,
    ) {
        let world_sk = key_from_seed(world_seed);
        let reg_sk = key_from_seed(reg_seed);
        let ann = make_announcement(
            &world_sk,
            name.clone(),
            "world description".to_owned(),
            vec![tag.clone()],
            occupancy,
            now,
            1,
        );
        let signed_ann = SignedAnnouncement::sign(&world_sk, ann).unwrap();

        let mut reg = Registry::new(reg_sk, "open test policy").unwrap();
        reg.include(signed_ann, now).unwrap();
        let published = reg.publish(now + 5).unwrap();
        prop_assert!(published.verify().is_ok());

        // Unfiltered query surfaces exactly 1 row with exact SHORT_ID_CHARS prefix.
        let all_filter = RegistryFilter {
            q: String::new(),
            tag: None,
            occupancy: None,
        };
        let view = query(&[published.clone()], &all_filter, now + 10);
        prop_assert_eq!(view.lists.len(), 1);
        prop_assert!(view.refused.is_empty());
        prop_assert_eq!(view.rows.len(), 1);
        let row = &view.rows[0];
        prop_assert_eq!(row.world_id_short.len(), SHORT_ID_CHARS);
        prop_assert!(row.world_id.starts_with(&row.world_id_short));
        prop_assert_eq!(row.name.as_str(), name.as_str());

        // Filtering by matching tag keeps the row; non-matching tag drops it.
        let match_filter = RegistryFilter {
            q: String::new(),
            tag: Some(tag),
            occupancy: Some(occupancy),
        };
        prop_assert_eq!(query(&[published.clone()], &match_filter, now + 10).rows.len(), 1);

        let miss_filter = RegistryFilter {
            q: String::new(),
            tag: Some("nonexistent-tag-zzz".to_owned()),
            occupancy: None,
        };
        prop_assert!(query(&[published.clone()], &miss_filter, now + 10).rows.is_empty());

        // Detail resolves exact world_id and returns NotFound for an unknown prefix.
        let found = detail(&[published.clone()], &row.world_id, now + 10).unwrap();
        prop_assert_eq!(found.rows[0].world_id.clone(), row.world_id.clone());
        let missing = detail(&[published], "0000000000000000", now + 10);
        prop_assert!(matches!(missing, Err(DetailError::NotFound(_))), "expected NotFound");

        // normalized_name is idempotent.
        let norm = normalized_name(&name);
        prop_assert_eq!(&norm, &normalized_name(&norm));
    }
}
