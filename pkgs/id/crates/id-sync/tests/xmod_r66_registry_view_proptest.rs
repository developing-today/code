//! Property-based audit suite for `id_sync::registry_view` (Run 66, Refs #4406).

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

fn arb_occupancy() -> impl Strategy<Value = Occupancy> {
    prop_oneof![
        Just(Occupancy::HasRoom),
        Just(Occupancy::NearFull),
        Just(Occupancy::Full),
    ]
}

fn sign_world(
    seed: u8,
    name: &str,
    description: &str,
    tags: &[String],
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
            tags: tags.to_vec(),
            visibility: Visibility::Listed,
            issued_at: NOW - 60,
            expires_at: NOW + 3_600,
            seq: 1,
            facts_hash: None,
        },
    )
    .ok()
}

fn build_single_list(worlds: Vec<SignedAnnouncement>) -> Option<Vec<SignedRegistryList>> {
    let mut reg = Registry::new(SigningKey::from_bytes(&[200; 32]), "open policy").ok()?;
    for ann in worlds {
        reg.include(ann, NOW - 30).ok()?;
    }
    let published = reg.publish(NOW - 5).ok()?;
    Some(vec![published])
}

proptest! {
    #[test]
    fn normalized_name_matches_nfkc_reference_and_is_idempotent(name in "\\PC{0,64}") {
        let got = normalized_name(&name);
        let expected: String = name
            .nfkc()
            .collect::<String>()
            .to_lowercase()
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ");
        prop_assert_eq!(got.as_str(), expected.as_str());
        prop_assert_eq!(normalized_name(&got), got);
    }

    #[test]
    fn query_ordering_short_ids_statements_and_json_roundtrip(
        names in prop::collection::vec("[A-Za-z][A-Za-z0-9 ]{0,15}", 1..=5),
        occupancies in prop::collection::vec(arb_occupancy(), 5..=5),
        tag in "[a-zA-Z]{2,10}",
    ) {
        let mut worlds = Vec::with_capacity(names.len());
        for (idx, name) in names.iter().enumerate() {
            let seed = u8::try_from(idx + 1).unwrap_or(1);
            let occ = occupancies[idx % occupancies.len()];
            if let Some(ann) = sign_world(
                seed,
                name.trim(),
                &format!("desc for {}", name.trim()),
                &[tag.clone()],
                occ,
            ) {
                worlds.push(ann);
            }
        }
        let lists = build_single_list(worlds);
        prop_assert!(lists.is_some());
        if let Some(lists) = lists {
            let view = query(&lists, &RegistryFilter::default(), NOW);
            prop_assert_eq!(statements(&lists, NOW), (view.lists.clone(), view.refused.clone()));
            for win in view.rows.windows(2) {
                prop_assert!(
                    (win[0].name.as_str(), win[0].world_id.as_str())
                        <= (win[1].name.as_str(), win[1].world_id.as_str())
                );
            }
            for row in &view.rows {
                prop_assert_eq!(row.world_id.len(), 64);
                prop_assert_eq!(row.world_id_short.len(), SHORT_ID_CHARS);
                prop_assert!(row.world_id.starts_with(&row.world_id_short));
                prop_assert!(!row.lookalikes.contains(&row.world_id));
            }
            let json = serde_json::to_string(&view);
            prop_assert!(json.is_ok());
            if let Ok(j) = json {
                let back: Result<RegistryView, _> = serde_json::from_str(&j);
                prop_assert!(back.is_ok());
                if let Ok(b) = back {
                    prop_assert_eq!(b, view);
                }
            }
        }
    }

    #[test]
    fn filter_conjunction_and_lookalikes_preserved_across_occupancy(
        base_name in "[A-Za-z]{3,12}",
        tag_a in "[a-z]{3,8}",
        tag_b in "[a-z]{3,8}",
    ) {
        let upper_spaced = format!("  {}  ", base_name.to_uppercase());
        let w1 = sign_world(11, &base_name, "first", &[tag_a.clone()], Occupancy::HasRoom);
        let w2 = sign_world(12, &upper_spaced, "second", &[tag_b], Occupancy::Full);
        prop_assert!(w1.is_some() && w2.is_some());
        if let (Some(a1), Some(a2)) = (w1, w2) {
            let lists = build_single_list(vec![a1, a2]);
            prop_assert!(lists.is_some());
            if let Some(lists) = lists {
                let all_view = query(&lists, &RegistryFilter::default(), NOW);
                prop_assert_eq!(all_view.rows.len(), 2);

                let filtered = query(
                    &lists,
                    &RegistryFilter {
                        q: base_name.to_lowercase(),
                        tag: Some(format!(" {} ", tag_a.to_uppercase())),
                        occupancy: Some(Occupancy::HasRoom),
                    },
                    NOW,
                );
                prop_assert_eq!(filtered.rows.len(), 1);
                let row = &filtered.rows[0];
                prop_assert_eq!(row.occupancy, Occupancy::HasRoom);
                prop_assert_eq!(row.tag_hint.as_deref(), Some(tag_a.as_str()));
                prop_assert_eq!(row.lookalikes.len(), 1);
                prop_assert_ne!(row.lookalikes[0].as_str(), row.world_id.as_str());
            }
        }
    }

    #[test]
    fn detail_rejects_non_hex_and_resolves_unique_full_id(
        non_hex in "[g-zG-Z!@#]{1,12}",
        world_name in "[A-Za-z]{3,12}",
    ) {
        let w = sign_world(21, &world_name, "detail test", &[], Occupancy::HasRoom);
        prop_assert!(w.is_some());
        if let Some(ann) = w {
            let lists = build_single_list(vec![ann]);
            prop_assert!(lists.is_some());
            if let Some(lists) = lists {
                prop_assert!(matches!(
                    detail(&lists, &non_hex, NOW),
                    Err(DetailError::NotHex(_))
                ));
                prop_assert!(matches!(
                    detail(&lists, "   ", NOW),
                    Err(DetailError::NotHex(_))
                ));
                let full_view = query(&lists, &RegistryFilter::default(), NOW);
                prop_assert_eq!(full_view.rows.len(), 1);
                let target_id = full_view.rows[0].world_id.clone();
                let lookup_arg = format!("  {}  ", target_id.to_uppercase());
                let found = detail(&lists, &lookup_arg, NOW);
                prop_assert!(found.is_ok());
                if let Ok(v) = found {
                    prop_assert_eq!(v.rows.len(), 1);
                    prop_assert_eq!(v.rows[0].world_id.as_str(), target_id.as_str());
                }
                let missing_hex = if target_id.starts_with('0') {
                    "f".repeat(64)
                } else {
                    "0".repeat(64)
                };
                prop_assert!(matches!(
                    detail(&lists, &missing_hex, NOW),
                    Err(DetailError::NotFound(_))
                ));
            }
        }
    }
}
