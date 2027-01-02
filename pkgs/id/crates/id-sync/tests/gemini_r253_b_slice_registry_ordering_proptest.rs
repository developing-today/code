#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, missing_docs)]
//! Property-based tests for `id_sync::federation::slices::B_SLICE_REGISTRY`.
//!
//! Verifies strict ascending numeric prefix ordering, global uniqueness,
//! canonical `bNN_<snake_case>` formatting, exact cardinality, and
//! non-membership of out-of-range synthetic slice names.
//! Refs #10160.

use id_sync::federation::slices::B_SLICE_REGISTRY;
use proptest::prelude::*;

fn parse_slice_number(name: &str) -> Option<u32> {
    let rest = name.strip_prefix('b')?;
    let (digits, suffix) = rest.split_once('_')?;
    if digits.len() != 2 || !digits.bytes().all(|b| b.is_ascii_digit()) || suffix.is_empty() {
        return None;
    }
    digits.parse::<u32>().ok()
}

proptest! {
    #[test]
    fn registry_numeric_prefixes_are_strictly_ascending_and_unique(
        a in 0_usize..B_SLICE_REGISTRY.len(),
        b in 0_usize..B_SLICE_REGISTRY.len(),
    ) {
        let num_a = parse_slice_number(B_SLICE_REGISTRY[a])
            .expect("every B_SLICE_REGISTRY entry must match bNN_<name>");
        let num_b = parse_slice_number(B_SLICE_REGISTRY[b])
            .expect("every B_SLICE_REGISTRY entry must match bNN_<name>");

        if a < b {
            prop_assert!(num_a < num_b, "expected {} < {} for indices {} < {}", num_a, num_b, a, b);
            prop_assert_ne!(B_SLICE_REGISTRY[a], B_SLICE_REGISTRY[b]);
        } else if a > b {
            prop_assert!(num_a > num_b, "expected {} > {} for indices {} > {}", num_a, num_b, a, b);
            prop_assert_ne!(B_SLICE_REGISTRY[a], B_SLICE_REGISTRY[b]);
        } else {
            prop_assert_eq!(num_a, num_b);
            prop_assert_eq!(B_SLICE_REGISTRY[a], B_SLICE_REGISTRY[b]);
        }
    }

    #[test]
    fn every_registry_entry_follows_canonical_snake_case_and_binary_search_finds_it(
        idx in 0_usize..B_SLICE_REGISTRY.len(),
    ) {
        let entry = B_SLICE_REGISTRY[idx];
        let num = parse_slice_number(entry).expect("valid bNN_ prefix");
        let suffix = entry.split_once('_').unwrap().1;

        prop_assert!(!suffix.starts_with('_'));
        prop_assert!(!suffix.ends_with('_'));
        prop_assert!(!suffix.contains("__"));
        prop_assert!(
            suffix
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_'),
            "non-canonical suffix in {entry:?}"
        );

        let found = B_SLICE_REGISTRY.binary_search_by_key(&num, |name| {
            parse_slice_number(name).unwrap()
        });
        prop_assert_eq!(found, Ok(idx));
    }

    #[test]
    fn out_of_range_synthetic_slice_names_are_never_in_registry(
        num in 33_u32..=99_u32,
        suffix in "[a-z][a-z0-9_]{1,16}",
    ) {
        let candidate = format!("b{num:02}_{suffix}");
        prop_assert!(!B_SLICE_REGISTRY.contains(&candidate.as_str()));
    }
}

#[test]
fn registry_has_expected_26_slice_inventory() {
    assert_eq!(B_SLICE_REGISTRY.len(), 26);
    assert_eq!(B_SLICE_REGISTRY[0], "b01_key_lifecycle");
    assert_eq!(B_SLICE_REGISTRY[25], "b32_ingest_gate");
}
