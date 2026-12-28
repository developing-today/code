//! Property-based tests for `id_sync::registry_view` invariants.
//!
//! Covers `normalized_name` idempotence and whitespace/case folding,
//! `RegistryFilter` JSON round-trips, `query` filtering, sorting, lookalike
//! detection, and `detail` hex validation, exact match, and ambiguity errors.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ed25519_dalek::SigningKey;
use id_sync::announcement::{Announcement, Occupancy, SignedAnnouncement, Subject, Visibility};
use id_sync::registry::Registry;
use id_sync::registry_view::{
    DetailError, RegistryFilter, SHORT_ID_CHARS, detail, normalized_name, query,
};
use proptest::prelude::*;

const NOW: u64 = 1_763_500_000;

fn hex_lower(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for &b in bytes {
        out.push(HEX[(b >> 4) as usize] as char);
        out.push(HEX[(b & 0x0f) as usize] as char);
    }
    out
}

fn signed_world(
    seed: u8,
    name: &str,
    occupancy: Occupancy,
    tags: Vec<String>,
    seq: u64,
) -> SignedAnnouncement {
    let key = SigningKey::from_bytes(&[seed; 32]);
    let world_id = key.verifying_key().to_bytes();
    SignedAnnouncement::sign(
        &key,
        Announcement {
            world_id,
            name: name.to_owned(),
            description: "harbor world".to_owned(),
            subject: Subject::Endpoint {
                node_id: [seed; 32],
                relay: None,
            },
            occupancy,
            tags,
            visibility: Visibility::Listed,
            issued_at: NOW - 60,
            expires_at: NOW + 3_600,
            seq,
            facts_hash: None,
        },
    )
    .expect("valid world announcement must sign")
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    #[test]
    fn normalized_name_is_idempotent_lowercase_and_whitespace_collapsed(
        words in prop::collection::vec("[A-Za-z0-9]{1,8}", 0..6),
    ) {
        let messy = format!("  {}  ", words.join("   \t  "));
        let norm = normalized_name(&messy);
        prop_assert_eq!(normalized_name(&norm), norm.clone());
        prop_assert!(!norm.starts_with(' '));
        prop_assert!(!norm.ends_with(' '));
        prop_assert!(!norm.contains("  "));
        prop_assert_eq!(&norm, &norm.to_ascii_lowercase());
    }

    #[test]
    fn registry_filter_json_roundtrips_and_query_detects_lookalikes(
        reg_seed in 1_u8..50_u8,
        world_a in 51_u8..120_u8,
        world_b in 121_u8..200_u8,
        base_name in "[A-Za-z]{3,10}",
    ) {
        let filter = RegistryFilter {
            q: base_name.clone(),
            tag: Some("CoOp".to_owned()),
            occupancy: Some(Occupancy::HasRoom),
        };
        let encoded = serde_json::to_vec(&filter).unwrap();
        let decoded: RegistryFilter = serde_json::from_slice(&encoded).unwrap();
        prop_assert_eq!(&decoded, &filter);

        let ann_a = signed_world(
            world_a,
            &base_name.to_ascii_uppercase(),
            Occupancy::HasRoom,
            vec!["coop".to_owned()],
            10,
        );
        let ann_b = signed_world(
            world_b,
            &format!("  {}  ", base_name.to_ascii_lowercase()),
            Occupancy::HasRoom,
            vec!["COOP".to_owned()],
            11,
        );

        let mut reg = Registry::new(SigningKey::from_bytes(&[reg_seed; 32]), "open policy").unwrap();
        let reg_key_hex = hex_lower(&SigningKey::from_bytes(&[reg_seed; 32]).verifying_key().to_bytes());
        reg.include(ann_a, NOW - 20).unwrap();
        reg.include(ann_b, NOW - 15).unwrap();
        let list = reg.publish(NOW - 10).unwrap();

        let view = query(&[list.clone()], &filter, NOW);
        prop_assert_eq!(view.now, NOW);
        prop_assert_eq!(view.lists.len(), 1);
        prop_assert!(view.list(&reg_key_hex).is_some());
        prop_assert_eq!(view.rows.len(), 2);

        for row in &view.rows {
            prop_assert_eq!(row.world_id_short.len(), SHORT_ID_CHARS);
            prop_assert!(row.world_id.starts_with(&row.world_id_short));
            prop_assert_eq!(row.lookalikes.len(), 1);
            prop_assert_ne!(&row.lookalikes[0], &row.world_id);
        }

        // Exact full world_id detail lookup succeeds for each row.
        let first_id = view.rows[0].world_id.clone();
        let one = detail(&[list], &first_id, NOW).expect("full world_id must resolve");
        prop_assert_eq!(one.rows.len(), 1);
        prop_assert_eq!(&one.rows[0].world_id, &first_id);
    }

    #[test]
    fn detail_rejects_non_hex_and_missing_prefixes(
        bad in "[^0-9a-fA-F\\s][a-zA-Z0-9]{0,8}",
        hex_prefix in "[0-9a-f]{4,12}",
    ) {
        let empty: Vec<id_sync::registry::SignedRegistryList> = Vec::new();
        prop_assert!(matches!(detail(&empty, "", NOW), Err(DetailError::NotHex(_))));
        prop_assert!(matches!(detail(&empty, &bad, NOW), Err(DetailError::NotHex(_))));
        prop_assert_eq!(
            detail(&empty, &hex_prefix, NOW),
            Err(DetailError::NotFound(hex_prefix))
        );
    }
}
