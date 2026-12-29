//! Property-based tests for `id_sync::registry_view` (`Refs #4406`).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ed25519_dalek::SigningKey;
use id_sync::announcement::{Announcement, Occupancy, SignedAnnouncement, Subject, Visibility};
use id_sync::registry::{Registry, SignedRegistryList};
use id_sync::registry_view::{
    DetailError, RegistryFilter, RegistryView, SHORT_ID_CHARS, detail, normalized_name, query,
    statements,
};
use proptest::prelude::*;
use unicode_normalization::UnicodeNormalization;

const NOW: u64 = 1_763_500_000;

fn occupancy_strategy() -> impl Strategy<Value = Occupancy> {
    prop_oneof![
        Just(Occupancy::HasRoom),
        Just(Occupancy::NearFull),
        Just(Occupancy::Full),
    ]
}

fn hex_encode(bytes: &[u8]) -> String {
    use std::fmt::Write as _;
    let mut out = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        let _ = write!(out, "{byte:02x}");
    }
    out
}

fn world_announcement(
    seed: u8,
    name: &str,
    description: &str,
    tags: Vec<String>,
    occupancy: Occupancy,
) -> Option<SignedAnnouncement> {
    let key = SigningKey::from_bytes(&[seed; 32]);
    SignedAnnouncement::sign(
        &key,
        Announcement {
            world_id: key.verifying_key().to_bytes(),
            name: name.to_owned(),
            description: description.to_owned(),
            subject: Subject::Endpoint {
                node_id: [seed.wrapping_add(1); 32],
                relay: None,
            },
            occupancy,
            tags,
            visibility: Visibility::Listed,
            issued_at: NOW - 60,
            expires_at: NOW + 3_600,
            seq: 1,
            facts_hash: None,
        },
    )
    .ok()
}

fn build_lists(
    worlds: &[(u8, String, String, Vec<String>, Occupancy)],
) -> Option<Vec<SignedRegistryList>> {
    let mut reg_a = Registry::new(SigningKey::from_bytes(&[100; 32]), "policy-a").ok()?;
    let mut reg_b = Registry::new(SigningKey::from_bytes(&[101; 32]), "policy-b").ok()?;
    for (idx, (seed, name, desc, tags, occ)) in worlds.iter().enumerate() {
        let ann = world_announcement(*seed, name, desc, tags.clone(), *occ)?;
        let _ = reg_a.include(ann.clone(), NOW - 30);
        if idx % 2 == 0 {
            let _ = reg_b.include(ann, NOW - 20);
        }
    }
    Some(vec![
        reg_a.publish(NOW - 5).ok()?,
        reg_b.publish(NOW - 5).ok()?,
    ])
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 64, ..ProptestConfig::default() })]

    #[test]
    fn normalized_name_is_idempotent_and_collapses_whitespace(raw in r"[\s\x20-\x7E\u{FF21}-\u{FF3A}]{0,48}") {
        let once = normalized_name(&raw);
        let twice = normalized_name(&once);
        prop_assert_eq!(&once, &twice);
        prop_assert_eq!(once.trim(), once.as_str());
        prop_assert!(!once.contains("  "));
    }

    #[test]
    fn normalized_name_ascii_fast_path_matches_unicode_nfkc_path(raw in "[\x09-\x7E]{0,64}") {
        let expected: String = raw
            .nfkc()
            .collect::<String>()
            .to_lowercase()
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ");
        prop_assert_eq!(normalized_name(&raw), expected);
    }

    #[test]
    fn query_ordering_statements_and_json_round_trip_hold(
        seeds in prop::collection::btree_set(1_u8..=40_u8, 1..=6),
        occ_filter in prop::option::of(occupancy_strategy()),
        tag_filter in prop::option::of(prop_oneof![
            Just("sailing".to_owned()),
            Just("  SAILING ".to_owned()),
            Just("maps".to_owned()),
            Just("   ".to_owned()),
        ]),
        q in prop_oneof![
            Just(String::new()),
            Just("harbor".to_owned()),
            Just("HARBOR".to_owned()),
            Just("atlas".to_owned()),
            Just("nonexistent-xyz".to_owned()),
        ],
    ) {
        let names = ["Harbor", "HARBOR", "Atlas", "Quarry", "Beacon", "Harbor  "];
        let tags_pool = ["Sailing", "maps", "crafting"];
        let occs = [Occupancy::HasRoom, Occupancy::NearFull, Occupancy::Full];

        let worlds: Vec<(u8, String, String, Vec<String>, Occupancy)> = seeds
            .iter()
            .enumerate()
            .map(|(i, &seed)| {
                let name = names[i % names.len()].to_owned();
                let desc = format!("desc for {name} #{seed}");
                let tags = vec![tags_pool[i % tags_pool.len()].to_owned()];
                let occ = occs[i % occs.len()];
                (seed, name, desc, tags, occ)
            })
            .collect();

        let Some(lists) = build_lists(&worlds) else {
            prop_assert!(false, "failed to build signed registry lists");
            return Ok(());
        };

        let filter = RegistryFilter {
            q,
            tag: tag_filter.clone(),
            occupancy: occ_filter,
        };
        let view = query(&lists, &filter, NOW);

        // Statements parity with view.lists / view.refused.
        let (stmt_lists, stmt_refused) = statements(&lists, NOW);
        prop_assert_eq!(&view.lists, &stmt_lists);
        prop_assert_eq!(&view.refused, &stmt_refused);

        // Deterministic ordering: by (name, world_id).
        let order: Vec<(&str, &str)> = view
            .rows
            .iter()
            .map(|r| (r.name.as_str(), r.world_id.as_str()))
            .collect();
        let mut sorted = order.clone();
        sorted.sort_unstable();
        prop_assert_eq!(order, sorted);

        // Row display invariants: short ID, non-self lookalikes, attribution count, tag_hint.
        let expected_tag_hint = tag_filter
            .as_deref()
            .map(|t| t.trim().to_lowercase())
            .filter(|t| !t.is_empty());
        for row in &view.rows {
            prop_assert_eq!(row.world_id_short.len(), SHORT_ID_CHARS);
            prop_assert!(row.world_id.starts_with(&row.world_id_short));
            prop_assert!(!row.lookalikes.contains(&row.world_id));
            prop_assert_eq!(row.attribution.len(), view.lists.len());
            prop_assert_eq!(&row.tag_hint, &expected_tag_hint);
            if let Some(wanted_occ) = occ_filter {
                prop_assert_eq!(row.occupancy, wanted_occ);
            }
            for attr in &row.attribution {
                prop_assert!(view.list(&attr.registry_key).is_some());
            }
        }

        // JSON round-trip preserves entire RegistryView verbatim.
        let encoded = serde_json::to_string(&view);
        prop_assert!(encoded.is_ok());
        if let Ok(json) = encoded {
            let decoded: Result<RegistryView, _> = serde_json::from_str(&json);
            prop_assert!(decoded.is_ok());
            if let Ok(round_tripped) = decoded {
                prop_assert_eq!(round_tripped, view);
            }
        }
    }

    #[test]
    fn detail_rejects_non_hex_and_resolves_unique_world_ids(
        seed in 1_u8..=40_u8,
        bad_input in prop_oneof![
            Just(String::new()),
            Just("   ".to_owned()),
            "[g-zG-Z]{1,12}",
            "0x[0-9a-f]{4}",
        ],
        prefix_len in 8_usize..=64_usize,
        uppercase in any::<bool>(),
    ) {
        let worlds = vec![(
            seed,
            "Harbor".to_owned(),
            "quiet harbor".to_owned(),
            vec!["sailing".to_owned()],
            Occupancy::HasRoom,
        )];
        let Some(lists) = build_lists(&worlds) else {
            prop_assert!(false, "failed to build lists");
            return Ok(());
        };

        prop_assert!(matches!(
            detail(&lists, &bad_input, NOW),
            Err(DetailError::NotHex(_))
        ));

        let full_id = hex_encode(&SigningKey::from_bytes(&[seed; 32]).verifying_key().to_bytes());
        let raw_prefix = &full_id[..prefix_len];
        let query_prefix = if uppercase {
            format!("  {}  ", raw_prefix.to_uppercase())
        } else {
            raw_prefix.to_owned()
        };
        let resolved = detail(&lists, &query_prefix, NOW);
        prop_assert!(resolved.is_ok());
        if let Ok(view) = resolved {
            prop_assert_eq!(view.rows.len(), 1);
            prop_assert_eq!(&view.rows[0].world_id, &full_id);
        }

        // Different seed key is not listed -> NotFound.
        let missing_id = hex_encode(
            &SigningKey::from_bytes(&[seed.wrapping_add(80); 32])
                .verifying_key()
                .to_bytes(),
        );
        prop_assert!(matches!(
            detail(&lists, &missing_id, NOW),
            Err(DetailError::NotFound(_))
        ));
    }
}
