//! Property-based tests for `id_sync::registry_view` (Crate Audit 1A).
//!
//! Covers `normalized_name` idempotence and case folding, `RegistryFilter`
//! query invariants, `statements` consistency, short-ID slicing, and
//! `detail` error/lookup paths. Refs #18468, #18467, #10712.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ed25519_dalek::SigningKey;
use id_sync::announcement::{Announcement, Occupancy, SignedAnnouncement, Subject, Visibility};
use id_sync::registry::{Registry, SignedRegistryList};
use id_sync::registry_view::{
    DetailError, RegistryFilter, SHORT_ID_CHARS, detail, normalized_name, query, statements,
};
use proptest::prelude::*;

const BASE_NOW: u64 = 1_763_500_000;

fn signed_world(seed: u8, name: &str, tags: &[&str], occupancy: Occupancy) -> SignedAnnouncement {
    let key = SigningKey::from_bytes(&[seed; 32]);
    SignedAnnouncement::sign(
        &key,
        Announcement {
            world_id: key.verifying_key().to_bytes(),
            name: name.to_owned(),
            description: format!("{name} description"),
            subject: Subject::Endpoint {
                node_id: [seed; 32],
                relay: None,
            },
            occupancy,
            tags: tags.iter().map(|t| (*t).to_owned()).collect(),
            visibility: Visibility::Listed,
            issued_at: BASE_NOW - 60,
            expires_at: BASE_NOW + 3_600,
            seq: 1,
            facts_hash: None,
        },
    )
    .unwrap()
}

fn build_lists() -> Vec<SignedRegistryList> {
    let mut reg_a = Registry::new(SigningKey::from_bytes(&[91; 32]), "policy-a").unwrap();
    reg_a
        .include(
            signed_world(1, "Harbor", &["Sailing", "Calm"], Occupancy::HasRoom),
            BASE_NOW - 30,
        )
        .unwrap();
    reg_a
        .include(
            signed_world(2, "Quarry", &["Mining"], Occupancy::Full),
            BASE_NOW - 30,
        )
        .unwrap();
    let mut reg_b = Registry::new(SigningKey::from_bytes(&[92; 32]), "policy-b").unwrap();
    reg_b
        .include(
            signed_world(3, "Atlas", &["Maps", "Sailing"], Occupancy::NearFull),
            BASE_NOW - 20,
        )
        .unwrap();
    vec![
        reg_a.publish(BASE_NOW - 5).unwrap(),
        reg_b.publish(BASE_NOW - 5).unwrap(),
    ]
}

fn occupancy_strategy() -> impl Strategy<Value = Occupancy> {
    prop_oneof![
        Just(Occupancy::HasRoom),
        Just(Occupancy::NearFull),
        Just(Occupancy::Full),
    ]
}

proptest! {
    #[test]
    fn normalized_name_is_idempotent_and_case_insensitive(
        raw in "[A-Za-z0-9 _-]{0,32}",
    ) {
        let norm = normalized_name(&raw);
        prop_assert_eq!(normalized_name(&norm), norm.clone());
        prop_assert_eq!(normalized_name(&raw.to_lowercase()), normalized_name(&raw.to_uppercase()));
        prop_assert_eq!(norm.trim(), norm.as_str());
    }

    #[test]
    fn query_filters_by_occupancy_and_preserves_short_id_invariants(
        occ in prop::option::of(occupancy_strategy()),
        tag_filter in prop::sample::select(vec![None, Some("sailing"), Some("SAILING"), Some("mining"), Some("nonexistent")]),
    ) {
        let lists = build_lists();
        let filter = RegistryFilter {
            q: String::new(),
            tag: tag_filter.map(str::to_owned),
            occupancy: occ,
        };
        let view = query(&lists, &filter, BASE_NOW);
        prop_assert_eq!(view.now, BASE_NOW);
        for row in &view.rows {
            prop_assert_eq!(row.world_id_short.len(), SHORT_ID_CHARS);
            prop_assert!(row.world_id.starts_with(&row.world_id_short));
            if let Some(expected_occ) = occ {
                prop_assert_eq!(row.occupancy, expected_occ);
            }
            if let Some(expected_tag) = tag_filter {
                let lower = expected_tag.to_lowercase();
                prop_assert!(row.tags.iter().any(|t| t.to_lowercase() == lower));
            }
        }
    }

    #[test]
    fn statements_match_query_lists_and_list_lookup(
        unknown_key in "[0-9a-f]{64}",
    ) {
        let lists = build_lists();
        let (stmt_lists, stmt_refused) = statements(&lists, BASE_NOW);
        let view = query(&lists, &RegistryFilter::default(), BASE_NOW);
        prop_assert_eq!(stmt_lists.len(), view.lists.len());
        prop_assert_eq!(stmt_refused.len(), view.refused.len());
        for lv in &view.lists {
            prop_assert!(view.list(&lv.registry_key).is_some());
        }
        if !view.lists.iter().any(|lv| lv.registry_key == unknown_key) {
            prop_assert!(view.list(&unknown_key).is_none());
        }
    }

    #[test]
    fn detail_handles_exact_id_not_hex_and_not_found(
        bad_non_hex in "[g-zG-Z!@#]{1,12}",
    ) {
        let lists = build_lists();
        let view = query(&lists, &RegistryFilter::default(), BASE_NOW);
        prop_assert!(!view.rows.is_empty());

        for row in &view.rows {
            let found = detail(&lists, &row.world_id, BASE_NOW).unwrap();
            prop_assert_eq!(found.rows.len(), 1);
            prop_assert_eq!(&found.rows[0].world_id, &row.world_id);
        }

        let err_non_hex = detail(&lists, &bad_non_hex, BASE_NOW).unwrap_err();
        prop_assert!(matches!(err_non_hex, DetailError::NotHex(_)));
        prop_assert!(!err_non_hex.to_string().is_empty());

        let missing = "ffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffff";
        let err_missing = detail(&lists, missing, BASE_NOW).unwrap_err();
        prop_assert!(matches!(err_missing, DetailError::NotFound(_)));
        prop_assert!(!err_missing.to_string().is_empty());
    }
}
