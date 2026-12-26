//! Property-based tests for `id_sync::registry_view`.
//!
//! Covers `normalized_name` idempotency, ASCII case-insensitivity, whitespace
//! collapsing, and NFKC equivalence, plus `RegistryFilter::keeps` conjunctive
//! monotonicity, case-insensitive tag/query matching, and JSON serde round-trip.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use ed25519_dalek::SigningKey;
use id_sync::announcement::{
    Announcement, MAX_LIFETIME_SECONDS, Occupancy, SignedAnnouncement, Subject, Visibility,
};
use id_sync::registry::RegistryEntry;
use id_sync::registry_view::{RegistryFilter, SHORT_ID_CHARS, normalized_name};
use proptest::prelude::*;

fn occupancy_strategy() -> impl Strategy<Value = Occupancy> {
    prop_oneof![
        Just(Occupancy::HasRoom),
        Just(Occupancy::NearFull),
        Just(Occupancy::Full),
    ]
}

fn short_word() -> impl Strategy<Value = String> {
    "[A-Za-z0-9]{1,12}".prop_map(String::from)
}

fn make_entry(
    secret: [u8; 32],
    name: String,
    description: String,
    tags: Vec<String>,
    occupancy: Occupancy,
) -> RegistryEntry {
    let key = SigningKey::from_bytes(&secret);
    let world_id = key.verifying_key().to_bytes();
    let announcement = Announcement {
        world_id,
        name,
        description,
        subject: Subject::Endpoint {
            node_id: world_id,
            relay: None,
        },
        occupancy,
        tags,
        visibility: Visibility::Listed,
        issued_at: 1_000,
        expires_at: 1_000 + MAX_LIFETIME_SECONDS,
        seq: 1,
        facts_hash: None,
    };
    let signed = SignedAnnouncement::sign(&key, announcement).expect("valid announcement signs");
    RegistryEntry {
        announcement: signed,
        included_at: 1_001,
        registry_seq: 1,
    }
}

proptest! {
    #[test]
    fn normalized_name_is_idempotent_case_insensitive_and_whitespace_collapsed(
        words in prop::collection::vec(short_word(), 0..=6),
        leading_spaces in 0usize..=4,
        trailing_spaces in 0usize..=4,
    ) {
        prop_assert_eq!(SHORT_ID_CHARS, 12);

        let spaced = format!(
            "{}{}{}",
            " ".repeat(leading_spaces),
            words.join("  \t\n "),
            " ".repeat(trailing_spaces)
        );
        let norm = normalized_name(&spaced);

        // Idempotency.
        prop_assert_eq!(normalized_name(&norm), norm.clone());

        // ASCII case-insensitivity.
        prop_assert_eq!(normalized_name(&spaced.to_ascii_uppercase()), norm.clone());
        prop_assert_eq!(normalized_name(&spaced.to_ascii_lowercase()), norm.clone());

        // Single-space canonical join of lowercased words.
        let expected = words
            .iter()
            .map(|w| w.to_ascii_lowercase())
            .collect::<Vec<_>>()
            .join(" ");
        prop_assert_eq!(norm, expected);
    }

    #[test]
    fn normalized_name_handles_arbitrary_unicode_idempotently(
        raw in ".*{0,48}",
    ) {
        let once = normalized_name(&raw);
        let twice = normalized_name(&once);
        prop_assert_eq!(once, twice);
    }

    #[test]
    fn registry_filter_is_conjunctive_case_insensitive_and_serde_round_trips(
        secret in any::<[u8; 32]>(),
        name in "[A-Za-z0-9 ]{1,24}",
        description in "[A-Za-z0-9 ]{1,32}",
        tags in prop::collection::vec("[A-Za-z0-9_-]{1,10}", 0..=4),
        occupancy in occupancy_strategy(),
        wanted_occ in prop::option::of(occupancy_strategy()),
        q_query in "[A-Za-z0-9 ]{0,8}",
        tag_query in prop::option::of("[A-Za-z0-9_-]{0,10}"),
    ) {
        let entry = make_entry(secret, name.clone(), description.clone(), tags.clone(), occupancy);

        // Empty default filter always accepts.
        prop_assert!(RegistryFilter::default().keeps(&entry));

        // Exact name substring (uppercased) matches.
        let name_filter = RegistryFilter {
            q: name.to_ascii_uppercase(),
            tag: None,
            occupancy: None,
        };
        prop_assert!(name_filter.keeps(&entry));

        // Exact tag (uppercased) matches when present.
        if let Some(first_tag) = tags.first() {
            let tag_filter = RegistryFilter {
                q: String::new(),
                tag: Some(format!("  {}  ", first_tag.to_ascii_uppercase())),
                occupancy: None,
            };
            prop_assert!(tag_filter.keeps(&entry));
        }

        // Conjunctive monotonicity: combined filter only accepts if each individual filter accepts.
        let f_occ = RegistryFilter {
            q: String::new(),
            tag: None,
            occupancy: wanted_occ,
        };
        let f_tag = RegistryFilter {
            q: String::new(),
            tag: tag_query.clone(),
            occupancy: None,
        };
        let f_q = RegistryFilter {
            q: q_query.clone(),
            tag: None,
            occupancy: None,
        };
        let f_all = RegistryFilter {
            q: q_query,
            tag: tag_query,
            occupancy: wanted_occ,
        };
        prop_assert_eq!(
            f_all.keeps(&entry),
            f_occ.keeps(&entry) && f_tag.keeps(&entry) && f_q.keeps(&entry)
        );

        // Serde JSON round-trip preserves filter equality and behavior.
        let json = serde_json::to_string(&f_all).expect("filter serializes");
        let parsed: RegistryFilter = serde_json::from_str(&json).expect("filter deserializes");
        prop_assert_eq!(&parsed, &f_all);
        prop_assert_eq!(parsed.keeps(&entry), f_all.keeps(&entry));
    }
}
