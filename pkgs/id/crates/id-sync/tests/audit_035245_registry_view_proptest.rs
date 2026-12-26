//! Property-based tests for `id_sync::registry_view`.
//!
//! Covers `normalized_name` idempotence and case/whitespace folding,
//! `RegistryFilter::keeps` conjunctive filtering semantics, `query` lookalike
//! symmetry and `SHORT_ID_CHARS` enforcement, and `detail` lookup errors.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use ed25519_dalek::SigningKey;
use id_sync::announcement::{Announcement, Occupancy, SignedAnnouncement, Subject, Visibility};
use id_sync::registry::Registry;
use id_sync::registry_view::{
    DetailError, RegistryFilter, SHORT_ID_CHARS, detail, normalized_name, query,
};
use proptest::prelude::*;

fn arb_occupancy() -> impl Strategy<Value = Occupancy> {
    prop_oneof![
        Just(Occupancy::HasRoom),
        Just(Occupancy::NearFull),
        Just(Occupancy::Full),
    ]
}

fn signed_announcement(
    seed: [u8; 32],
    name: &str,
    description: &str,
    tags: Vec<String>,
    occupancy: Occupancy,
    now: u64,
) -> SignedAnnouncement {
    let key = SigningKey::from_bytes(&seed);
    let world_id = key.verifying_key().to_bytes();
    let ann = Announcement {
        world_id,
        name: name.to_owned(),
        description: description.to_owned(),
        subject: Subject::Program {
            content_hash: [0xAB; 32],
        },
        occupancy,
        tags,
        visibility: Visibility::Listed,
        issued_at: now.saturating_sub(5),
        expires_at: now.saturating_add(1_800),
        seq: 1,
        facts_hash: None,
    };
    SignedAnnouncement::sign(&key, ann).unwrap()
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn normalized_name_is_idempotent_trimmed_and_case_folded(
        raw in ".{0,64}",
        words in prop::collection::vec("[A-Za-z0-9]{1,8}", 1..=4),
    ) {
        let once = normalized_name(&raw);
        let twice = normalized_name(&once);
        prop_assert_eq!(&once, &twice);
        prop_assert!(!once.starts_with(' ') && !once.ends_with(' '));
        prop_assert!(!once.contains("  "));

        let padded = format!("  {}  ", words.join("   "));
        let upper = words
            .iter()
            .map(|w| w.to_ascii_uppercase())
            .collect::<Vec<_>>()
            .join("\t");
        prop_assert_eq!(normalized_name(&padded), normalized_name(&upper));
    }

    #[test]
    fn registry_filter_keeps_enforces_conjunctive_predicates(
        reg_seed in any::<[u8; 32]>(),
        world_seed in any::<[u8; 32]>(),
        occ in arb_occupancy(),
        wanted_occ in prop::option::of(arb_occupancy()),
        tag in "[a-z]{2,8}",
        name in "[a-z]{3,10}",
        now in 1_000u64..100_000u64,
    ) {
        let mut reg = Registry::new(SigningKey::from_bytes(&reg_seed), "open").unwrap();
        let ann = signed_announcement(world_seed, &name, "desc", vec![tag.clone()], occ, now);
        reg.include(ann, now).unwrap();
        let list = reg.publish(now).unwrap();
        let entry = &list.list.entries[0];

        prop_assert!(RegistryFilter::default().keeps(entry));

        let occ_filter = RegistryFilter {
            occupancy: wanted_occ,
            ..RegistryFilter::default()
        };
        prop_assert_eq!(occ_filter.keeps(entry), wanted_occ.is_none_or(|w| w == occ));

        let tag_filter = RegistryFilter {
            tag: Some(tag.to_ascii_uppercase()),
            ..RegistryFilter::default()
        };
        prop_assert!(tag_filter.keeps(entry));

        let q_filter = RegistryFilter {
            q: name[..2].to_ascii_uppercase(),
            ..RegistryFilter::default()
        };
        prop_assert!(q_filter.keeps(entry));
    }

    #[test]
    fn query_links_lookalikes_symmetrically_and_detail_handles_invalid_ids(
        reg_seed in any::<[u8; 32]>(),
        world_a in any::<[u8; 32]>(),
        world_b in any::<[u8; 32]>(),
        base_name in "[a-z]{3,10}",
        non_hex in "[g-zG-Z]{4,12}",
        now in 1_000u64..100_000u64,
    ) {
        prop_assume!(world_a != world_b);
        let mut reg = Registry::new(SigningKey::from_bytes(&reg_seed), "policy").unwrap();
        reg.include(
            signed_announcement(world_a, &base_name, "a", vec!["tag".to_owned()], Occupancy::HasRoom, now),
            now,
        )
        .unwrap();
        reg.include(
            signed_announcement(
                world_b,
                &format!("  {}  ", base_name.to_ascii_uppercase()),
                "b",
                vec!["tag".to_owned()],
                Occupancy::HasRoom,
                now,
            ),
            now,
        )
        .unwrap();
        let list = reg.publish(now).unwrap();

        let view = query(&[list.clone()], &RegistryFilter::default(), now);
        prop_assert_eq!(view.rows.len(), 2);
        prop_assert_eq!(view.lists.len(), 1);
        prop_assert!(view.refused.is_empty());
        for row in &view.rows {
            prop_assert_eq!(row.world_id_short.chars().count(), SHORT_ID_CHARS);
            prop_assert_eq!(row.lookalikes.len(), 1);
        }

        prop_assert!(matches!(detail(&[list.clone()], &non_hex, now), Err(DetailError::NotHex(_))));
        prop_assert!(matches!(detail(&[list], "deadbeef", now), Err(DetailError::NotFound(_))));
    }
}
