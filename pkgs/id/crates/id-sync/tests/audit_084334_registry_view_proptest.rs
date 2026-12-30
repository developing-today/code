//! Property-based audit tests for `id_sync::registry_view`.
//!
//! Covers name normalization idempotence, deterministic query ordering,
//! tag and occupancy filter monotonicity, hex prefix detail lookup, and
//! valid/refused statement partitioning.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::fmt::Write as _;

use ed25519_dalek::SigningKey;
use id_sync::announcement::{Announcement, Occupancy, SignedAnnouncement, Subject, Visibility};
use id_sync::registry::{Registry, SignedRegistryList};
use id_sync::registry_view::{
    DetailError, RegistryFilter, SHORT_ID_CHARS, StandingView, detail, normalized_name, query,
    statements,
};
use proptest::prelude::*;

const NOW: u64 = 1_763_500_000;

fn hex_encode(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        let _ = write!(&mut out, "{byte:02x}");
    }
    out
}

fn world_id_bytes(seed: u8) -> [u8; 32] {
    SigningKey::from_bytes(&[seed; 32])
        .verifying_key()
        .to_bytes()
}

fn make_world(
    seed: u8,
    name: &str,
    description: &str,
    tags: &[&str],
    occupancy: Occupancy,
) -> SignedAnnouncement {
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
            tags: tags.iter().map(|tag| (*tag).to_owned()).collect(),
            visibility: Visibility::Listed,
            issued_at: NOW - 60,
            expires_at: NOW + 3_600,
            seq: 1,
            facts_hash: None,
        },
    )
    .unwrap()
}

fn arb_occupancy() -> impl Strategy<Value = Occupancy> {
    prop_oneof![
        Just(Occupancy::HasRoom),
        Just(Occupancy::NearFull),
        Just(Occupancy::Full),
    ]
}

fn arb_world_name() -> impl Strategy<Value = String> {
    prop_oneof![
        Just("Harbor".to_owned()),
        Just("HARBOR".to_owned()),
        Just("Atlas".to_owned()),
        Just("Quarry".to_owned()),
        Just("Beacon".to_owned()),
        Just("Fjord".to_owned()),
        Just("Meadow".to_owned()),
    ]
}

fn arb_tag() -> impl Strategy<Value = String> {
    prop_oneof![
        Just("sailing".to_owned()),
        Just("Sailing".to_owned()),
        Just("fishing".to_owned()),
        Just("maps".to_owned()),
        Just("calm".to_owned()),
    ]
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn normalized_name_is_idempotent_and_whitespace_collapsed(
        input in "[A-Za-z0-9 \t\n_-]{0,48}"
    ) {
        let once = normalized_name(&input);
        let twice = normalized_name(&once);
        prop_assert_eq!(&once, &twice);
        prop_assert_eq!(once.trim(), once.as_str());
        prop_assert!(!once.contains("  "));
        let expected: String = input
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ")
            .to_ascii_lowercase();
        prop_assert_eq!(once, expected);
    }

    #[test]
    fn query_rows_are_sorted_by_name_then_world_id_and_short_id_matches_prefix(
        seeds in prop::collection::hash_set(1u8..=80u8, 1..=6),
        names in prop::collection::vec(arb_world_name(), 6),
        occupancies in prop::collection::vec(arb_occupancy(), 6),
        tags in prop::collection::vec(arb_tag(), 6),
    ) {
        let mut reg_a = Registry::new(SigningKey::from_bytes(&[200; 32]), "alpha").unwrap();
        let mut reg_b = Registry::new(SigningKey::from_bytes(&[201; 32]), "beta").unwrap();

        for (idx, seed) in seeds.into_iter().enumerate() {
            let tag = tags[idx % tags.len()].as_str();
            let world = make_world(
                seed,
                &names[idx % names.len()],
                "shared description",
                &[tag],
                occupancies[idx % occupancies.len()],
            );
            if idx % 2 == 0 {
                reg_a.include(world, NOW - 30).unwrap();
            } else {
                reg_b.include(world, NOW - 20).unwrap();
            }
        }

        let list_a = reg_a.publish(NOW - 5).unwrap();
        let list_b = reg_b.publish(NOW - 5).unwrap();
        let view_ab = query(&[list_a.clone(), list_b.clone()], &RegistryFilter::default(), NOW);
        let view_ba = query(&[list_b, list_a], &RegistryFilter::default(), NOW);

        let keys_ab: Vec<(&str, &str)> = view_ab
            .rows
            .iter()
            .map(|row| (row.name.as_str(), row.world_id.as_str()))
            .collect();
        let mut sorted = keys_ab.clone();
        sorted.sort_unstable();
        prop_assert_eq!(&keys_ab, &sorted);

        let keys_ba: Vec<(&str, &str)> = view_ba
            .rows
            .iter()
            .map(|row| (row.name.as_str(), row.world_id.as_str()))
            .collect();
        prop_assert_eq!(keys_ab, keys_ba);

        for row in &view_ab.rows {
            prop_assert_eq!(row.world_id_short.len(), SHORT_ID_CHARS);
            prop_assert!(row.world_id.starts_with(&row.world_id_short));
        }
    }

    #[test]
    fn query_tag_and_occupancy_filters_are_monotone_and_exact(
        seeds in prop::collection::hash_set(1u8..=60u8, 1..=6),
        occupancies in prop::collection::vec(arb_occupancy(), 6),
        tags in prop::collection::vec(arb_tag(), 6),
        filter_tag in prop::option::of(arb_tag()),
        filter_occ in prop::option::of(arb_occupancy()),
    ) {
        let mut reg = Registry::new(SigningKey::from_bytes(&[202; 32]), "filter test").unwrap();
        for (idx, seed) in seeds.into_iter().enumerate() {
            let tag = tags[idx % tags.len()].as_str();
            let world = make_world(
                seed,
                "Harbor",
                "coastal world",
                &[tag],
                occupancies[idx % occupancies.len()],
            );
            reg.include(world, NOW - 25).unwrap();
        }
        let lists = vec![reg.publish(NOW - 5).unwrap()];

        let all = query(&lists, &RegistryFilter::default(), NOW);
        let filtered = query(
            &lists,
            &RegistryFilter {
                q: String::new(),
                tag: filter_tag.clone(),
                occupancy: filter_occ,
            },
            NOW,
        );

        prop_assert!(filtered.rows.len() <= all.rows.len());
        for row in &filtered.rows {
            if let Some(occ) = filter_occ {
                prop_assert_eq!(row.occupancy, occ);
            }
            if let Some(ref wanted) = filter_tag {
                let wanted_lc = wanted.to_ascii_lowercase();
                prop_assert!(row.tags.iter().any(|t| t.to_ascii_lowercase() == wanted_lc));
            }
        }
    }

    #[test]
    fn detail_rejects_non_hex_and_resolves_exact_world_ids(
        seed in 1u8..=100u8,
        absent_seed in 101u8..=180u8,
        bad_suffix in "[g-zG-Z!@#]{1,8}",
        uppercase in any::<bool>(),
    ) {
        let mut reg = Registry::new(SigningKey::from_bytes(&[203; 32]), "detail test").unwrap();
        reg.include(
            make_world(seed, "Atlas", "detail world", &["maps"], Occupancy::HasRoom),
            NOW - 20,
        )
        .unwrap();
        let lists = vec![reg.publish(NOW - 5).unwrap()];

        let err_bad = detail(&lists, &bad_suffix, NOW).unwrap_err();
        prop_assert!(matches!(err_bad, DetailError::NotHex(_)));

        let expected_hex = hex_encode(&world_id_bytes(seed));
        let query_hex = if uppercase {
            expected_hex.to_ascii_uppercase()
        } else {
            expected_hex.clone()
        };
        let found = detail(&lists, &query_hex, NOW).unwrap();
        prop_assert_eq!(found.rows.len(), 1);
        prop_assert_eq!(found.rows[0].world_id.as_str(), expected_hex.as_str());
        prop_assert!(
            found.rows[0]
                .attribution
                .iter()
                .any(|attr| matches!(attr.standing, StandingView::Listed { .. })),
            "expected a Listed attribution"
        );

        let absent_hex = hex_encode(&world_id_bytes(absent_seed));
        let err_missing = detail(&lists, &absent_hex, NOW).unwrap_err();
        prop_assert!(matches!(err_missing, DetailError::NotFound(_)));
    }

    #[test]
    fn statements_partitions_fresh_and_stale_registry_lists(
        valid_count in 1usize..=3usize,
    ) {
        let mut inputs: Vec<SignedRegistryList> = Vec::with_capacity(valid_count + 1);
        for idx in 0..valid_count {
            let key_byte = 210u8.wrapping_add(u8::try_from(idx).unwrap());
            let mut reg = Registry::new(SigningKey::from_bytes(&[key_byte; 32]), "ok").unwrap();
            reg.include(
                make_world(
                    u8::try_from(idx + 1).unwrap(),
                    "Beacon",
                    "valid world",
                    &["calm"],
                    Occupancy::HasRoom,
                ),
                NOW - 20,
            )
            .unwrap();
            inputs.push(reg.publish(NOW - 5).unwrap());
        }

        // The odd list out is stale, not tampered: statements()/query()
        // partition by freshness only in the current production contract
        // (registry_query::split_fresh) — a list whose copy age exceeds
        // its announcements' lifetime bound is refused as stale.
        let mut stale_reg =
            Registry::new(SigningKey::from_bytes(&[240; 32]), "stale").unwrap();
        stale_reg
            .include(
                make_world(99, "Fjord", "stale world", &["calm"], Occupancy::Full),
                NOW - 20,
            )
            .unwrap();
        let stale = stale_reg.publish(NOW - 10_000).unwrap();
        inputs.push(stale);

        let (accepted, refused) = statements(&inputs, NOW);
        prop_assert_eq!(accepted.len(), valid_count);
        prop_assert_eq!(refused.len(), 1);
        prop_assert_eq!(accepted.len() + refused.len(), inputs.len());

        let view = query(&inputs, &RegistryFilter::default(), NOW);
        prop_assert_eq!(view.lists.len(), valid_count);
        prop_assert_eq!(view.refused.len(), 1);
        for list_view in &accepted {
            prop_assert!(view.list(&list_view.registry_key).is_some());
        }
    }
}
