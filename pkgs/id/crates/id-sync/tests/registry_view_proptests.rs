//! Property-based tests for [`id_sync::registry_view`].
//!
//! Covers `normalized_name` idempotence and whitespace/case folding,
//! `RegistryFilter::keeps` conjunctive filtering (query, tag, occupancy),
//! `query` view projection and lookalike grouping, and `detail` lookup
//! error paths (`DetailError::NotHex`, `DetailError::NotFound`).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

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

fn make_signed_announcement(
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
            content_hash: [0xCD; 32],
        },
        occupancy,
        tags,
        visibility: Visibility::Listed,
        issued_at: now.saturating_sub(10),
        expires_at: now.saturating_add(3_600),
        seq: 1,
        facts_hash: None,
    };
    SignedAnnouncement::sign(&key, ann).expect("valid announcement signs")
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn normalized_name_is_idempotent_and_whitespace_collapsed(raw in ".{0,64}") {
        let once = normalized_name(&raw);
        let twice = normalized_name(&once);
        prop_assert_eq!(&once, &twice, "normalized_name must be idempotent");
        prop_assert!(!once.starts_with(' ') && !once.ends_with(' '));
        prop_assert!(!once.contains("  "), "whitespace must collapse to single spaces");
    }

    #[test]
    fn normalized_name_matches_ascii_case_and_padding(
        words in prop::collection::vec("[A-Za-z0-9]{1,8}", 1..=4),
    ) {
        let spaced = format!("  {}  ", words.join("   "));
        let upper = words
            .iter()
            .map(|w| w.to_ascii_uppercase())
            .collect::<Vec<_>>()
            .join("\t");
        prop_assert_eq!(normalized_name(&spaced), normalized_name(&upper));
    }

    #[test]
    fn registry_filter_keeps_obeys_conjunctive_semantics(
        reg_seed in any::<[u8; 32]>(),
        world_seed in any::<[u8; 32]>(),
        occ in arb_occupancy(),
        wanted_occ in prop::option::of(arb_occupancy()),
        tag in "[a-z]{2,8}",
        name in "[a-z]{3,10}",
        now in 1_000u64..100_000u64,
    ) {
        let mut reg = Registry::new(SigningKey::from_bytes(&reg_seed), "open").expect("registry");
        let ann = make_signed_announcement(
            world_seed,
            &name,
            "shared description",
            vec![tag.clone()],
            occ,
            now,
        );
        reg.include(ann, now).expect("include");
        let list = reg.publish(now).expect("publish");
        let entry = &list.list.entries[0];

        // Empty filter keeps every entry.
        prop_assert!(RegistryFilter::default().keeps(entry));

        // Occupancy filter matches iff wanted_occ is None or equals entry occupancy.
        let occ_filter = RegistryFilter {
            occupancy: wanted_occ,
            ..RegistryFilter::default()
        };
        prop_assert_eq!(
            occ_filter.keeps(entry),
            wanted_occ.is_none_or(|w| w == occ)
        );

        // Case-insensitive tag match succeeds with uppercase variant.
        let tag_filter = RegistryFilter {
            tag: Some(tag.to_ascii_uppercase()),
            ..RegistryFilter::default()
        };
        prop_assert!(tag_filter.keeps(entry));

        // Query substring matches case-insensitively on name.
        let q_filter = RegistryFilter {
            q: name[..2].to_ascii_uppercase(),
            ..RegistryFilter::default()
        };
        prop_assert!(q_filter.keeps(entry));
    }

    #[test]
    fn query_detects_lookalikes_and_enforces_short_id_length(
        reg_seed in any::<[u8; 32]>(),
        world_a in any::<[u8; 32]>(),
        world_b in any::<[u8; 32]>(),
        base_name in "[a-z]{3,10}",
        now in 1_000u64..100_000u64,
    ) {
        prop_assume!(world_a != world_b);
        let mut reg = Registry::new(SigningKey::from_bytes(&reg_seed), "policy").expect("reg");
        let ann_a = make_signed_announcement(
            world_a,
            &base_name,
            "first world",
            vec!["sim".to_owned()],
            Occupancy::HasRoom,
            now,
        );
        let ann_b = make_signed_announcement(
            world_b,
            &format!("  {}  ", base_name.to_ascii_uppercase()),
            "second world",
            vec!["sim".to_owned()],
            Occupancy::HasRoom,
            now,
        );
        reg.include(ann_a, now).expect("include a");
        reg.include(ann_b, now).expect("include b");
        let list = reg.publish(now).expect("publish");

        let view = query(&[list], &RegistryFilter::default(), now);
        prop_assert_eq!(view.rows.len(), 2);
        prop_assert_eq!(view.lists.len(), 1);
        prop_assert!(view.refused.is_empty());

        for row in &view.rows {
            prop_assert_eq!(row.world_id_short.chars().count(), SHORT_ID_CHARS);
            prop_assert_eq!(
                row.lookalikes.len(),
                1,
                "each row sharing normalized name must list the other as a lookalike"
            );
        }
    }

    #[test]
    fn detail_rejects_non_hex_and_missing_keys(
        reg_seed in any::<[u8; 32]>(),
        non_hex in "[g-zG-Z]{4,12}",
        now in 1_000u64..100_000u64,
    ) {
        let mut reg = Registry::new(SigningKey::from_bytes(&reg_seed), "policy").expect("reg");
        let list = reg.publish(now).expect("publish");
        let err = detail(&[list.clone()], &non_hex, now);
        prop_assert!(matches!(err, Err(DetailError::NotHex(_))));

        let missing = detail(&[list], "deadbeef", now);
        prop_assert!(matches!(missing, Err(DetailError::NotFound(_))));
    }
}
