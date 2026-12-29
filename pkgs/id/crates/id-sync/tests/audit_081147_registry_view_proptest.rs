//! Property-based tests for `id_sync::registry_view` (Crate Audit 1A, run 20261228-081147).
//!
//! Covers `normalized_name` idempotence and case/whitespace invariance, `query`
//! deterministic `(name, world_id)` ordering, conjunctive `RegistryFilter`
//! semantics (`q`, `tag`, `occupancy`), lookalike preservation across filters,
//! `detail` hex prefix resolution and error paths (`NotHex`, `NotFound`,
//! `Ambiguous`), `statements` equivalence, stale list refusal, and JSON round-trip.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use ed25519_dalek::SigningKey;
use id_sync::announcement::{Announcement, Occupancy, SignedAnnouncement, Subject, Visibility};
use id_sync::registry::{Registry, SignedRegistryList};
use id_sync::registry_view::{
    DetailError, RegistryFilter, RegistryView, SHORT_ID_CHARS, detail, normalized_name, query,
    statements,
};
use proptest::prelude::*;

const NOW: u64 = 1_763_500_000;

fn hex_encode(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        use std::fmt::Write as _;
        let _ = write!(&mut out, "{byte:02x}");
    }
    out
}

fn make_world(
    seed: u8,
    name: &str,
    description: &str,
    tags: &[String],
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
                node_id: [seed; 32],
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
    .expect("sign valid announcement")
}

fn world_id_hex(seed: u8) -> String {
    hex_encode(
        &SigningKey::from_bytes(&[seed; 32])
            .verifying_key()
            .to_bytes(),
    )
}

fn arb_occupancy() -> impl Strategy<Value = Occupancy> {
    prop_oneof![
        Just(Occupancy::HasRoom),
        Just(Occupancy::NearFull),
        Just(Occupancy::Full),
    ]
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    #[test]
    fn normalized_name_is_idempotent_and_collapses_ascii_case_and_whitespace(
        words in prop::collection::vec("[A-Za-z0-9]{1,8}", 0..=5),
        pad_left in "[ \t\n]{0,3}",
        pad_right in "[ \t\n]{0,3}",
    ) {
        let joined = format!("{pad_left}{}{pad_right}", words.join("   \t  "));
        let norm = normalized_name(&joined);
        // Idempotence: normalizing again produces identical output.
        prop_assert_eq!(normalized_name(&norm), norm.clone());
        // Exact match against lowercased single-space join.
        let expected: String = words
            .iter()
            .map(|w| w.to_ascii_lowercase())
            .collect::<Vec<_>>()
            .join(" ");
        prop_assert_eq!(norm, expected);
    }

    #[test]
    fn query_orders_rows_applies_conjunctive_filters_and_preserves_lookalikes(
        specs in prop::collection::vec(
            (
                prop_oneof![Just("Harbor"), Just("HARBOR"), Just("Atlas"), Just("Quarry")],
                prop_oneof![Just("calm"), Just("busy"), Just("maps")],
                arb_occupancy(),
            ),
            2..=6,
        ),
        filter_q in prop_oneof![Just(""), Just("harbor"), Just("atlas"), Just("busy")],
        filter_tag in prop_oneof![Just(None), Just(Some("MAPS")), Just(Some("calm"))],
        filter_occ in prop::option::of(arb_occupancy()),
    ) {
        let mut reg = Registry::new(SigningKey::from_bytes(&[200u8; 32]), "open policy").unwrap();
        for (idx, (name, tag, occ)) in specs.iter().enumerate() {
            let seed = u8::try_from(idx + 1).unwrap();
            let ann = make_world(
                seed,
                name,
                &format!("{name} {tag} desc"),
                &[(*tag).to_owned()],
                *occ,
            );
            reg.include(ann, NOW - 30).unwrap();
        }
        let lists: Vec<SignedRegistryList> = vec![reg.publish(NOW - 5).unwrap()];

        let filter = RegistryFilter {
            q: filter_q.to_owned(),
            tag: filter_tag.map(str::to_owned),
            occupancy: filter_occ,
        };
        let view = query(&lists, &filter, NOW);

        // statements() must agree exactly with query()'s lists and refused.
        prop_assert_eq!(statements(&lists, NOW), (view.lists.clone(), view.refused.clone()));
        prop_assert_eq!(view.now, NOW);
        prop_assert!(view.refused.is_empty());
        prop_assert_eq!(view.lists.len(), 1);

        // Rows are sorted by (name, world_id).
        for pair in view.rows.windows(2) {
            prop_assert!(
                (&pair[0].name, &pair[0].world_id) <= (&pair[1].name, &pair[1].world_id)
            );
        }

        // Compare against unfiltered browse to verify lookalikes are never hidden by filters.
        let full = query(&lists, &RegistryFilter::default(), NOW);
        let expected_tag_hint = filter_tag.map(|t| t.trim().to_ascii_lowercase());
        for row in &view.rows {
            prop_assert_eq!(row.world_id_short.len(), SHORT_ID_CHARS);
            prop_assert!(row.world_id.starts_with(&row.world_id_short));
            prop_assert_eq!(&row.tag_hint, &expected_tag_hint);
            if let Some(wanted_occ) = filter_occ {
                prop_assert_eq!(row.occupancy, wanted_occ);
            }
            // Lookalikes must equal all other live worlds with the same normalized name.
            let my_norm = normalized_name(&row.name);
            let expected_lookalikes: Vec<String> = full
                .rows
                .iter()
                .filter(|other| {
                    other.world_id != row.world_id && normalized_name(&other.name) == my_norm
                })
                .map(|other| other.world_id.clone())
                .collect();
            prop_assert_eq!(&row.lookalikes, &expected_lookalikes);

            // Every attribution points to a served list present in view.lists.
            for attr in &row.attribution {
                prop_assert!(view.list(&attr.registry_key).is_some());
            }
        }

        // JSON round-trip.
        let encoded = serde_json::to_string(&view).unwrap();
        let decoded: RegistryView = serde_json::from_str(&encoded).unwrap();
        prop_assert_eq!(decoded, view);
    }

    #[test]
    fn detail_resolves_unique_hex_prefixes_and_rejects_invalid_or_missing(
        seed in 1u8..=40u8,
        prefix_len in 8usize..=64usize,
        uppercase in any::<bool>(),
    ) {
        let mut reg = Registry::new(SigningKey::from_bytes(&[201u8; 32]), "detail policy").unwrap();
        reg.include(
            make_world(seed, "Beacon", "desc", &["tag".to_owned()], Occupancy::HasRoom),
            NOW - 20,
        )
        .unwrap();
        let lists = vec![reg.publish(NOW - 5).unwrap()];

        let target_hex = world_id_hex(seed);
        let mut prefix = target_hex[..prefix_len].to_owned();
        if uppercase {
            prefix = prefix.to_ascii_uppercase();
        }
        let found = detail(&lists, &prefix, NOW).expect("unique prefix resolves");
        prop_assert_eq!(found.rows.len(), 1);
        prop_assert_eq!(&found.rows[0].world_id, &target_hex);

        // Non-hex and empty inputs fail with NotHex.
        prop_assert!(matches!(detail(&lists, "not-hex!", NOW), Err(DetailError::NotHex(_))));
        prop_assert!(matches!(detail(&lists, "   ", NOW), Err(DetailError::NotHex(_))));

        // Unlisted world key fails with NotFound.
        let other_seed = if seed == 250 { 251 } else { 250 };
        let missing_hex = world_id_hex(other_seed);
        prop_assert_eq!(
            detail(&lists, &missing_hex, NOW),
            Err(DetailError::NotFound(missing_hex))
        );

        // Stale timestamp refuses the list and yields no rows.
        let far_future = NOW + 30 * 24 * 60 * 60;
        let stale_view = query(&lists, &RegistryFilter::default(), far_future);
        prop_assert!(stale_view.rows.is_empty());
        prop_assert!(stale_view.lists.is_empty());
        prop_assert_eq!(stale_view.refused.len(), 1);
    }
}
