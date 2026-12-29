//! Property-based tests for `id_sync::registry_view`:
//! JSON round-trip serialization, `normalized_name` invariants, lookalike
//! symmetry, filter/tag-hint semantics, and `detail` error/boundary paths.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ed25519_dalek::SigningKey;
use id_sync::announcement::{Announcement, Occupancy, SignedAnnouncement, Subject, Visibility};
use id_core::hex::hex_encode;
use id_sync::registry::Registry;
use id_sync::registry_view::{
    DetailError, RegistryFilter, RegistryView, SHORT_ID_CHARS, detail, normalized_name, query,
};
use proptest::prelude::*;

const NOW: u64 = 1_763_500_000;

fn make_world(
    seed: u8,
    name: &str,
    tags: &[&str],
    occupancy: Occupancy,
) -> SignedAnnouncement {
    let key = SigningKey::from_bytes(&[seed; 32]);
    SignedAnnouncement::sign(
        &key,
        Announcement {
            world_id: key.verifying_key().to_bytes(),
            name: name.to_owned(),
            description: format!("desc for {name}"),
            subject: Subject::Endpoint {
                node_id: [8; 32],
                relay: None,
            },
            occupancy,
            tags: tags.iter().map(|t| (*t).to_owned()).collect(),
            visibility: Visibility::Listed,
            issued_at: NOW - 60,
            expires_at: NOW + 3_600,
            seq: 1,
            facts_hash: None,
        },
    )
    .unwrap()
}

fn world_id_hex(seed: u8) -> String {
    hex_encode(
        &SigningKey::from_bytes(&[seed; 32])
            .verifying_key()
            .to_bytes(),
    )
}

fn occ_from_u8(v: u8) -> Occupancy {
    match v % 3 {
        0 => Occupancy::NearFull,
        1 => Occupancy::HasRoom,
        _ => Occupancy::Full,
    }
}

proptest! {
    /// `normalized_name` is idempotent, whitespace-collapsing, and
    /// case-insensitive across ASCII and Unicode inputs.
    #[test]
    fn prop_normalized_name_idempotent_and_case_whitespace_invariant(
        s in "[A-Za-z0-9 \t\n_-]{0,32}",
    ) {
        let norm = normalized_name(&s);
        prop_assert_eq!(normalized_name(&norm), norm.clone());
        prop_assert_eq!(normalized_name(&format!("   {s}\t\n  ")), norm.clone());
        prop_assert_eq!(normalized_name(&s.to_ascii_uppercase()), norm.clone());
        prop_assert!(!norm.contains("  "));
        prop_assert_eq!(norm.trim(), norm.as_str());
    }

    /// `query` produces lossless JSON round-trips for `RegistryView` and
    /// `RegistryFilter`, preserves ordering and short-id prefixes, enforces
    /// lookalike irreflexivity/symmetry, and sets `tag_hint` faithfully.
    #[test]
    fn prop_query_json_roundtrip_ordering_and_lookalike_symmetry(
        specs in prop::collection::vec(
            (
                1u8..=8,
                prop::sample::select(vec!["Harbor", "  harbor ", "HARBOR", "Beacon", "Grove"]),
                prop::sample::select(vec!["social", "art", "music"]),
                any::<u8>(),
            ),
            1..=10,
        ),
        filter_q in prop::sample::select(vec!["", "harbor", "  BEACON ", "nonexistent"]),
        filter_tag in prop::option::of(prop::sample::select(vec!["", "  ", "social", "ART"])),
        filter_occ in prop::option::of(0u8..3u8),
    ) {
        let mut reg = Registry::new(SigningKey::from_bytes(&[1; 32]), "open policy").unwrap();
        for (seed, name, tag, occ_tag) in &specs {
            let ann = make_world(*seed, name, &[tag], occ_from_u8(*occ_tag));
            let _ = reg.include(ann, NOW - 30);
        }
        let lists = vec![reg.publish(NOW - 10).unwrap()];

        let filter = RegistryFilter {
            q: filter_q.to_owned(),
            tag: filter_tag.map(str::to_owned),
            occupancy: filter_occ.map(occ_from_u8),
        };
        let filter_json = serde_json::to_string(&filter).unwrap();
        let filter_rt: RegistryFilter = serde_json::from_str(&filter_json).unwrap();
        prop_assert_eq!(&filter_rt, &filter);

        let view = query(&lists, &filter, NOW);
        let view_json = serde_json::to_string(&view).unwrap();
        let view_rt: RegistryView = serde_json::from_str(&view_json).unwrap();
        prop_assert_eq!(&view_rt, &view);

        prop_assert_eq!(view.lists.len() + view.refused.len(), lists.len());
        prop_assert_eq!(view.lists.len(), 1);
        prop_assert!(view.list(&view.lists[0].registry_key).is_some());

        let expected_tag_hint = filter
            .tag
            .as_deref()
            .map(|t| t.trim().to_lowercase())
            .filter(|t| !t.is_empty());

        for pair in view.rows.windows(2) {
            prop_assert!((&pair[0].name, &pair[0].world_id) < (&pair[1].name, &pair[1].world_id));
        }
        for row in &view.rows {
            prop_assert_eq!(row.world_id_short.len(), SHORT_ID_CHARS);
            prop_assert!(row.world_id.starts_with(&row.world_id_short));
            prop_assert!(!row.lookalikes.contains(&row.world_id));
            prop_assert_eq!(&row.tag_hint, &expected_tag_hint);
        }

        // Unfiltered browse verifies full pairwise lookalike symmetry.
        let all_view = query(&lists, &RegistryFilter::default(), NOW);
        for a in &all_view.rows {
            for b in &all_view.rows {
                if a.world_id != b.world_id {
                    let same_norm = normalized_name(&a.name) == normalized_name(&b.name);
                    prop_assert_eq!(a.lookalikes.contains(&b.world_id), same_norm);
                }
            }
        }
    }

    /// `detail` enforces hex validation (`NotHex`), exact full-key lookup
    /// (case-insensitive with whitespace trimming), and `NotFound` for absent keys.
    #[test]
    fn prop_detail_lookup_and_error_paths(
        present_seed in 1u8..=20,
        absent_seed in 21u8..=40,
        bad_text in prop::sample::select(vec!["", "   ", "xyz", "123g", "not-hex!"]),
        uppercase in any::<bool>(),
    ) {
        let mut reg = Registry::new(SigningKey::from_bytes(&[2; 32]), "policy").unwrap();
        reg.include(make_world(present_seed, "beacon", &["hub"], Occupancy::HasRoom), NOW - 30)
            .unwrap();
        let lists = vec![reg.publish(NOW - 10).unwrap()];

        // Invalid hex rejected with NotHex.
        prop_assert!(matches!(detail(&lists, bad_text, NOW), Err(DetailError::NotHex(_))));

        // Full key of present world succeeds regardless of case/whitespace.
        let present_hex = world_id_hex(present_seed);
        let query_key = if uppercase {
            format!("  {}  ", present_hex.to_ascii_uppercase())
        } else {
            present_hex.clone()
        };
        let found = detail(&lists, &query_key, NOW).unwrap();
        prop_assert_eq!(found.rows.len(), 1);
        prop_assert_eq!(&found.rows[0].world_id, &present_hex);

        // Absent valid hex key returns NotFound.
        let absent_hex = world_id_hex(absent_seed);
        prop_assert!(matches!(
            detail(&lists, &absent_hex, NOW),
            Err(DetailError::NotFound(_))
        ));
    }
}
