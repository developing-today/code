//! Invariant and property-based tests for `id_sync::federation::slices::B_SLICE_REGISTRY`
//! (Run 249, `2027-01-02T02:34:56Z`; Refs #10160, Refs #12232).
//!
//! Verifies the 26-entry B-slice inventory in `src/federation/slices/mod.rs`:
//! exact cardinality, pairwise uniqueness, strict numeric `bNN_` monotonicity,
//! valid ASCII snake_case module naming, and absence of path separators or
//! whitespace.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, missing_docs)]

use std::collections::BTreeSet;

use id_sync::federation::slices::B_SLICE_REGISTRY;
use proptest::prelude::*;

fn parse_slice_number(name: &str) -> u16 {
    let rest = name
        .strip_prefix('b')
        .expect("slice name must start with 'b'");
    let (digits, _) = rest
        .split_once('_')
        .expect("slice name must contain '_' after bNN");
    assert_eq!(digits.len(), 2, "slice prefix must be 2 digits: {name}");
    digits
        .parse::<u16>()
        .expect("slice prefix digits must parse as u16")
}

#[test]
fn b_slice_registry_has_exact_26_unique_entries_in_range() {
    assert_eq!(B_SLICE_REGISTRY.len(), 26);
    let unique: BTreeSet<&str> = B_SLICE_REGISTRY.iter().copied().collect();
    assert_eq!(unique.len(), B_SLICE_REGISTRY.len());
    assert_eq!(B_SLICE_REGISTRY.first().copied(), Some("b01_key_lifecycle"));
    assert_eq!(B_SLICE_REGISTRY.last().copied(), Some("b32_ingest_gate"));
}

proptest! {
    /// Every entry in `B_SLICE_REGISTRY` is a well-formed `bNN_<snake_case>`
    /// Rust module identifier with no whitespace or path separators.
    #[test]
    fn every_registry_entry_is_valid_b_slice_identifier(
        idx in 0usize..B_SLICE_REGISTRY.len(),
    ) {
        let entry = B_SLICE_REGISTRY[idx];
        let num = parse_slice_number(entry);
        prop_assert!((1..=99).contains(&num));

        let suffix = &entry[4..];
        prop_assert!(!suffix.is_empty());
        prop_assert!(suffix.as_bytes()[0].is_ascii_lowercase());
        prop_assert!(suffix.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_'));
        prop_assert!(!entry.contains('/'));
        prop_assert!(!entry.contains('\\'));
        prop_assert!(!entry.chars().any(char::is_whitespace));
    }

    /// For any two distinct indices in `B_SLICE_REGISTRY`, their entries are
    /// distinct and their `bNN` numeric prefixes are strictly ordered.
    #[test]
    fn registry_ordering_is_strictly_increasing_by_slice_number(
        a in 0usize..B_SLICE_REGISTRY.len(),
        b in 0usize..B_SLICE_REGISTRY.len(),
    ) {
        let name_a = B_SLICE_REGISTRY[a];
        let name_b = B_SLICE_REGISTRY[b];
        let num_a = parse_slice_number(name_a);
        let num_b = parse_slice_number(name_b);

        if a < b {
            prop_assert!(num_a < num_b, "{name_a} must precede {name_b}");
            prop_assert_ne!(name_a, name_b);
        } else if a > b {
            prop_assert!(num_a > num_b, "{name_a} must follow {name_b}");
            prop_assert_ne!(name_a, name_b);
        } else {
            prop_assert_eq!(num_a, num_b);
            prop_assert_eq!(name_a, name_b);
        }
    }
}
