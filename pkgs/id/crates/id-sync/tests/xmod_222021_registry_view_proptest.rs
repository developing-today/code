//! Property-based tests for `id_sync::registry_view` (Refs #18468).
//!
//! Covers `normalized_name`, conjunctive `RegistryFilter` semantics, lookalike
//! preservation across filters, `detail` hex prefix resolution and errors,
//! `statements` fresh-vs-stale list splitting, and JSON round-tripping.

use std::fmt::Write as _;

use ed25519_dalek::SigningKey;
use id_sync::announcement::{Announcement, Occupancy, SignedAnnouncement, Subject, Visibility};
use id_sync::registry::{Registry, SignedRegistryList};
use id_sync::registry_view::{
    DetailError, RegistryFilter, RegistryView, SHORT_ID_CHARS, detail, normalized_name, query,
    statements,
};
use proptest::prelude::*;

fn to_hex(bytes: &[u8; 32]) -> String {
    let mut out = String::with_capacity(64);
    for byte in bytes {
        let _ = write!(out, "{byte:02x}");
    }
    out
}

fn build_announcement(
    seed: [u8; 32],
    name: &str,
    tags: &[&str],
    occupancy: Occupancy,
    issued_at: u64,
    expires_at: u64,
) -> Result<SignedAnnouncement, TestCaseError> {
    let key = SigningKey::from_bytes(&seed);
    let body = Announcement {
        world_id: key.verifying_key().to_bytes(),
        name: name.to_owned(),
        description: format!("{name} world"),
        subject: Subject::Endpoint {
            node_id: [8; 32],
            relay: None,
        },
        occupancy,
        tags: tags.iter().map(|t| (*t).to_owned()).collect(),
        visibility: Visibility::Listed,
        issued_at,
        expires_at,
        seq: 1,
        facts_hash: None,
    };
    SignedAnnouncement::sign(&key, body)
        .map_err(|_| TestCaseError::fail("signing valid announcement failed"))
}

fn build_list(
    reg_seed: [u8; 32],
    policy: &str,
    entries: Vec<(SignedAnnouncement, u64)>,
    published_at: u64,
) -> Result<SignedRegistryList, TestCaseError> {
    let mut reg = Registry::new(SigningKey::from_bytes(&reg_seed), policy)
        .map_err(|_| TestCaseError::fail("creating valid registry failed"))?;
    for (ann, included_at) in entries {
        reg.include(ann, included_at)
            .map_err(|_| TestCaseError::fail("including valid announcement failed"))?;
    }
    reg.publish(published_at)
        .map_err(|_| TestCaseError::fail("publishing registry list failed"))
}

proptest! {
    #[test]
    fn normalized_name_ascii_is_idempotent_case_insensitive_and_collapses_whitespace(
        s in "[A-Za-z0-9 \t\n]{0,48}",
    ) {
        let norm = normalized_name(&s);
        prop_assert_eq!(normalized_name(&norm), norm.clone());
        prop_assert!(!norm.starts_with(' '));
        prop_assert!(!norm.ends_with(' '));
        prop_assert!(!norm.contains("  "));
        prop_assert_eq!(normalized_name(&format!("  {}  ", s.to_uppercase())), norm);
    }

    #[test]
    fn normalized_name_unicode_is_idempotent_and_matches_fullwidth_ascii(
        raw in "[a-z0-9]{1,16}",
        any_s in "\\PC{0,32}",
    ) {
        let any_norm = normalized_name(&any_s);
        prop_assert_eq!(normalized_name(&any_norm), any_norm);

        let fullwidth: String = raw
            .chars()
            .filter_map(|c| char::from_u32((c as u32).saturating_add(0xFEE0)))
            .collect();
        prop_assert_eq!(normalized_name(&fullwidth), normalized_name(&raw));
    }

    #[test]
    fn query_filters_are_conjunctive_case_insensitive_and_set_tag_hint(
        reg_seed in any::<[u8; 32]>(),
        w1_seed in any::<[u8; 32]>(),
        w2_seed in any::<[u8; 32]>(),
        now in 10_000u64..1_000_000_000,
    ) {
        prop_assume!(w1_seed != w2_seed);

        let w1 = build_announcement(
            w1_seed,
            "Harbor",
            &["Sailing"],
            Occupancy::HasRoom,
            now - 60,
            now + 3_600,
        )?;
        let w2 = build_announcement(
            w2_seed,
            "Quarry",
            &["Mining"],
            Occupancy::Full,
            now - 60,
            now + 3_600,
        )?;
        let list = build_list(reg_seed, "open listing", vec![(w1, now - 30), (w2, now - 30)], now - 5)?;
        let lists = vec![list];

        let all = query(&lists, &RegistryFilter::default(), now);
        prop_assert_eq!(all.rows.len(), 2);
        prop_assert_eq!(all.rows[0].name.as_str(), "Harbor");
        prop_assert_eq!(all.rows[1].name.as_str(), "Quarry");
        prop_assert_eq!(all.rows[0].tag_hint.as_deref(), None);
        prop_assert_eq!(all.rows[0].world_id_short.len(), SHORT_ID_CHARS);

        let matched = query(
            &lists,
            &RegistryFilter {
                q: "  HARB ".to_owned(),
                tag: Some(" SAILING ".to_owned()),
                occupancy: Some(Occupancy::HasRoom),
            },
            now,
        );
        prop_assert_eq!(matched.rows.len(), 1);
        prop_assert_eq!(matched.rows[0].name.as_str(), "Harbor");
        prop_assert_eq!(matched.rows[0].tag_hint.as_deref(), Some("sailing"));

        let empty = query(
            &lists,
            &RegistryFilter {
                q: "harbor".to_owned(),
                tag: None,
                occupancy: Some(Occupancy::Full),
            },
            now,
        );
        prop_assert!(empty.rows.is_empty());
    }

    #[test]
    fn lookalikes_are_preserved_even_when_filter_excludes_collision_partner(
        reg_seed in any::<[u8; 32]>(),
        w1_seed in any::<[u8; 32]>(),
        w2_seed in any::<[u8; 32]>(),
        now in 10_000u64..1_000_000_000,
    ) {
        prop_assume!(w1_seed != w2_seed);

        let w1 = build_announcement(
            w1_seed,
            "  Harbor  ",
            &["calm"],
            Occupancy::HasRoom,
            now - 60,
            now + 3_600,
        )?;
        let w2 = build_announcement(
            w2_seed,
            "HARBOR",
            &["busy"],
            Occupancy::Full,
            now - 60,
            now + 3_600,
        )?;
        let w1_hex = to_hex(&w1.announcement.world_id);
        let w2_hex = to_hex(&w2.announcement.world_id);
        let list = build_list(reg_seed, "open listing", vec![(w1, now - 30), (w2, now - 30)], now - 5)?;

        let view = query(
            &[list],
            &RegistryFilter {
                q: String::new(),
                tag: None,
                occupancy: Some(Occupancy::HasRoom),
            },
            now,
        );
        prop_assert_eq!(view.rows.len(), 1);
        prop_assert_eq!(view.rows[0].world_id.as_str(), w1_hex.as_str());
        prop_assert_eq!(view.rows[0].lookalikes.clone(), vec![w2_hex]);
    }

    #[test]
    fn detail_resolves_unique_hex_prefix_and_rejects_non_hex_or_missing(
        reg_seed in any::<[u8; 32]>(),
        w1_seed in any::<[u8; 32]>(),
        w2_seed in any::<[u8; 32]>(),
        now in 10_000u64..1_000_000_000,
        prefix_len in 8usize..=64,
    ) {
        prop_assume!(w1_seed != w2_seed);

        let w1 = build_announcement(
            w1_seed,
            "Harbor",
            &["calm"],
            Occupancy::HasRoom,
            now - 60,
            now + 3_600,
        )?;
        let w2 = build_announcement(
            w2_seed,
            "Quarry",
            &["calm"],
            Occupancy::HasRoom,
            now - 60,
            now + 3_600,
        )?;
        let w1_hex = to_hex(&w1.announcement.world_id);
        let w2_hex = to_hex(&w2.announcement.world_id);
        prop_assume!(w1_hex.get(..8) != w2_hex.get(..8));

        let list = build_list(reg_seed, "open listing", vec![(w1, now - 30), (w2, now - 30)], now - 5)?;
        let lists = vec![list];

        let Some(prefix) = w1_hex.get(..prefix_len) else {
            return Err(TestCaseError::fail("prefix slice out of range"));
        };
        let Ok(found) = detail(&lists, &format!("  {}  ", prefix.to_uppercase()), now) else {
            return Err(TestCaseError::fail("unique hex prefix should resolve"));
        };
        prop_assert_eq!(found.rows.len(), 1);
        prop_assert_eq!(found.rows[0].world_id.as_str(), w1_hex.as_str());

        prop_assert!(matches!(detail(&lists, "", now), Err(DetailError::NotHex(_))));
        prop_assert!(matches!(detail(&lists, "not-hex!", now), Err(DetailError::NotHex(_))));

        let missing_hex = "0".repeat(64);
        if missing_hex != w1_hex && missing_hex != w2_hex {
            prop_assert!(matches!(
                detail(&lists, &missing_hex, now),
                Err(DetailError::NotFound(_))
            ));
        }
    }

    #[test]
    fn statements_and_view_preserve_fresh_list_and_refuse_stale_list(
        reg_a_seed in any::<[u8; 32]>(),
        reg_b_seed in any::<[u8; 32]>(),
        w_seed in any::<[u8; 32]>(),
        now in 100_000u64..1_000_000_000,
        extra_stale in 1u64..10_000,
    ) {
        prop_assume!(reg_a_seed != reg_b_seed);

        let fresh_ann = build_announcement(
            w_seed,
            "Harbor",
            &["calm"],
            Occupancy::HasRoom,
            now - 60,
            now + 3_540,
        )?;
        let fresh_list = build_list(reg_a_seed, "fresh policy", vec![(fresh_ann, now - 30)], now - 5)?;

        let pub_b = now - 3_600 - extra_stale;
        let stale_ann = build_announcement(
            w_seed,
            "Harbor",
            &["calm"],
            Occupancy::HasRoom,
            pub_b - 60,
            pub_b + 3_540,
        )?;
        let stale_list = build_list(reg_b_seed, "stale policy", vec![(stale_ann, pub_b - 30)], pub_b)?;

        let input = vec![fresh_list, stale_list];
        let (served, refused) = statements(&input, now);
        prop_assert_eq!(served.len(), 1);
        prop_assert_eq!(refused.len(), 1);

        let view = query(&input, &RegistryFilter::default(), now);
        prop_assert_eq!(view.lists.len(), 1);
        prop_assert_eq!(view.refused.len(), 1);
        prop_assert_eq!(view.list(&served[0].registry_key), Some(&served[0]));
        prop_assert_eq!(view.list(&refused[0].registry_key), None);
    }

    #[test]
    fn registry_view_json_round_trips_losslessly(
        reg_seed in any::<[u8; 32]>(),
        w_seed in any::<[u8; 32]>(),
        now in 10_000u64..1_000_000_000,
        q in "[a-zA-Z0-9 ]{0,16}",
        tag in prop::option::of("[a-zA-Z]{1,10}"),
    ) {
        let ann = build_announcement(
            w_seed,
            "Harbor",
            &["sailing"],
            Occupancy::HasRoom,
            now - 60,
            now + 3_600,
        )?;
        let list = build_list(reg_seed, "open listing", vec![(ann, now - 30)], now - 5)?;
        let filter = RegistryFilter {
            q,
            tag,
            occupancy: None,
        };
        let view = query(&[list], &filter, now);

        let Ok(json) = serde_json::to_string(&view) else {
            return Err(TestCaseError::fail("serializing RegistryView failed"));
        };
        let Ok(decoded) = serde_json::from_str::<RegistryView>(&json) else {
            return Err(TestCaseError::fail("deserializing RegistryView failed"));
        };
        prop_assert_eq!(decoded, view);
    }
}
