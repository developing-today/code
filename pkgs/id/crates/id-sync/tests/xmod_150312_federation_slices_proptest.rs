#![forbid(unsafe_code)]
//! Integration property-based tests for `id_sync::federation::slices`
//! (run `150312`, `B_SLICE_REGISTRY` canonical naming, strict ascending numeric
//! slice ordering, uniqueness, prefix lookup, and Rust identifier invariants).

use std::collections::HashSet;

use id_sync::federation::slices::B_SLICE_REGISTRY;
use proptest::prelude::*;

fn parse_slice_number(name: &str) -> Option<u16> {
    let rest = name.strip_prefix('b')?;
    let (digits, suffix) = rest.split_once('_')?;
    if digits.len() != 2 || suffix.is_empty() {
        return None;
    }
    digits.parse::<u16>().ok()
}

proptest! {
    #[test]
    fn b_slice_registry_names_follow_canonical_bnn_snake_case_format(
        raw_idx in any::<usize>(),
    ) {
        prop_assert!(!B_SLICE_REGISTRY.is_empty());
        let idx = raw_idx % B_SLICE_REGISTRY.len();
        let name = B_SLICE_REGISTRY[idx];
        let bytes = name.as_bytes();

        prop_assert!(bytes.len() > 4);
        prop_assert_eq!(bytes[0], b'b');
        prop_assert!(bytes[1].is_ascii_digit());
        prop_assert!(bytes[2].is_ascii_digit());
        prop_assert_eq!(bytes[3], b'_');
        prop_assert!(!name.ends_with('_'));
        prop_assert!(!name.contains("__"));
        prop_assert!(
            name.bytes()
                .all(|ch| ch.is_ascii_lowercase() || ch.is_ascii_digit() || ch == b'_')
        );
    }

    #[test]
    fn b_slice_registry_is_strictly_ascending_by_numeric_slice_id(
        a_raw in any::<usize>(),
        b_raw in any::<usize>(),
    ) {
        let len = B_SLICE_REGISTRY.len();
        let i = a_raw % len;
        let j = b_raw % len;
        prop_assume!(i < j);

        let num_i = match parse_slice_number(B_SLICE_REGISTRY[i]) {
            Some(n) => n,
            None => return Err(TestCaseError::fail("failed to parse slice id at i")),
        };
        let num_j = match parse_slice_number(B_SLICE_REGISTRY[j]) {
            Some(n) => n,
            None => return Err(TestCaseError::fail("failed to parse slice id at j")),
        };
        prop_assert!(num_i < num_j);
    }

    #[test]
    fn b_slice_registry_has_exact_cardinality_and_unique_names(
        a_raw in any::<usize>(),
        b_raw in any::<usize>(),
    ) {
        prop_assert_eq!(B_SLICE_REGISTRY.len(), 26);

        let unique: HashSet<&str> = B_SLICE_REGISTRY.iter().copied().collect();
        prop_assert_eq!(unique.len(), B_SLICE_REGISTRY.len());

        let i = a_raw % B_SLICE_REGISTRY.len();
        let j = b_raw % B_SLICE_REGISTRY.len();
        prop_assert_eq!(i == j, B_SLICE_REGISTRY[i] == B_SLICE_REGISTRY[j]);
    }

    #[test]
    fn b_slice_registry_prefix_lookup_and_non_member_rejection(
        raw_idx in any::<usize>(),
        extra in "[a-z0-9]{1,8}",
    ) {
        let idx = raw_idx % B_SLICE_REGISTRY.len();
        let entry = B_SLICE_REGISTRY[idx];
        let prefix = &entry[..4];

        let matches: Vec<&str> = B_SLICE_REGISTRY
            .iter()
            .copied()
            .filter(|name| name.starts_with(prefix))
            .collect();
        prop_assert_eq!(matches.as_slice(), &[entry]);

        let extended = format!("{entry}_{extra}");
        prop_assert!(!B_SLICE_REGISTRY.contains(&extended.as_str()));

        let synthetic_zero = format!("b00_{extra}");
        prop_assert!(!B_SLICE_REGISTRY.contains(&synthetic_zero.as_str()));

        let synthetic_high = format!("b99_{extra}");
        prop_assert!(!B_SLICE_REGISTRY.contains(&synthetic_high.as_str()));
    }

    #[test]
    fn b_slice_registry_covers_core_anchors_and_valid_rust_identifiers(
        raw_idx in any::<usize>(),
    ) {
        let idx = raw_idx % B_SLICE_REGISTRY.len();
        let entry = B_SLICE_REGISTRY[idx];

        let mut chars = entry.chars();
        let first_char = match chars.next() {
            Some(ch) => ch,
            None => return Err(TestCaseError::fail("registry entry must be non-empty")),
        };
        prop_assert!(first_char.is_ascii_lowercase());
        prop_assert!(chars.all(|ch| ch.is_ascii_lowercase() || ch.is_ascii_digit() || ch == '_'));

        prop_assert_eq!(B_SLICE_REGISTRY.first().copied(), Some("b01_key_lifecycle"));
        prop_assert_eq!(B_SLICE_REGISTRY.last().copied(), Some("b32_ingest_gate"));
    }
}
