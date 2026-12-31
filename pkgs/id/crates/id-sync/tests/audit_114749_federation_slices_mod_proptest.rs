//! Property-based tests for `federation::slices` registry and `record_join` re-export
//! (Run 223 audit, seed `9b1046ec38fa545c`, Refs #10160 #12232 #12279 #4406).

use std::collections::BTreeSet;

use id_sync::federation::record_join as parent_record_join;
use id_sync::federation::slices::{B_SLICE_REGISTRY, record_join as slices_record_join};
use proptest::prelude::*;

fn parse_b_slice_num(name: &str) -> Option<u32> {
    let rest = name.strip_prefix('b')?;
    let (digits, suffix) = rest.split_once('_')?;
    if digits.len() != 2 || suffix.is_empty() {
        return None;
    }
    if !suffix
        .bytes()
        .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
    {
        return None;
    }
    digits.parse::<u32>().ok()
}

proptest! {
    /// Verifies that every entry in `B_SLICE_REGISTRY` follows canonical `bNN_<snake_case>`
    /// naming, has a unique slice number in `1..=32`, and the registry is strictly ordered.
    #[test]
    fn prop_registry_monotonic_slice_numbers(
        i in 0usize..B_SLICE_REGISTRY.len(),
        j in 0usize..B_SLICE_REGISTRY.len(),
    ) {
        prop_assert_eq!(B_SLICE_REGISTRY.len(), 26);

        let name_i = B_SLICE_REGISTRY[i];
        let name_j = B_SLICE_REGISTRY[j];
        let num_i = parse_b_slice_num(name_i);
        let num_j = parse_b_slice_num(name_j);
        prop_assert!(num_i.is_some());
        prop_assert!(num_j.is_some());

        if let (Some(ni), Some(nj)) = (num_i, num_j) {
            prop_assert!((1..=32).contains(&ni));
            prop_assert!((1..=32).contains(&nj));
            if i < j {
                prop_assert!(ni < nj);
                prop_assert_ne!(name_i, name_j);
            } else if i == j {
                prop_assert_eq!(ni, nj);
                prop_assert_eq!(name_i, name_j);
            } else {
                prop_assert!(ni > nj);
            }
        }
    }

    /// Verifies that arbitrary non-canonical strings (altered case, whitespace,
    /// invalid prefixes, or unallocated slice numbers like `b00`, `b10`..`b14`, `b26`)
    /// are never present in `B_SLICE_REGISTRY`.
    #[test]
    fn prop_registry_rejects_non_canonical_names(
        candidate in "[A-Z0-9_ -]{1,32}",
        unallocated in prop_oneof![
            Just("b00_reserved"),
            Just("b10_unallocated"),
            Just("b11_unallocated"),
            Just("b12_unallocated"),
            Just("b13_unallocated"),
            Just("b14_unallocated"),
            Just("b26_unallocated"),
            Just("b33_out_of_range"),
        ],
    ) {
        prop_assert!(!B_SLICE_REGISTRY.contains(&candidate.as_str()));
        prop_assert!(!B_SLICE_REGISTRY.contains(&unallocated));
    }

    /// Verifies that `federation::slices::record_join` re-exports the exact same
    /// `is_joined_record` and `check_join` semantics as `federation::record_join`.
    #[test]
    fn prop_reexported_record_join_matches_parent_module(
        event_id in any::<[u8; 32]>(),
        verifying_key in any::<[u8; 32]>(),
        object_id in any::<[u8; 32]>(),
        body in prop::collection::vec(any::<u8>(), 0..256),
    ) {
        let via_slices_is = slices_record_join::is_joined_record(&event_id, &body);
        let via_parent_is = parent_record_join::is_joined_record(&event_id, &body);
        prop_assert_eq!(via_slices_is, via_parent_is);

        let via_slices_chk =
            slices_record_join::check_join(&event_id, &verifying_key, &object_id, &body);
        let via_parent_chk =
            parent_record_join::check_join(&event_id, &verifying_key, &object_id, &body);
        prop_assert_eq!(via_slices_chk, via_parent_chk);
    }

    /// Verifies that a body addressed by its own BLAKE3 digest always claims the
    /// record join, while any mismatched `event_id` is refused with `EventIdMismatch`.
    #[test]
    fn prop_reexported_record_join_blake3_claim_and_mismatch(
        verifying_key in any::<[u8; 32]>(),
        object_id in any::<[u8; 32]>(),
        body in prop::collection::vec(any::<u8>(), 0..256),
        flip_idx in 0usize..32,
        flip_mask in 1u8..=255,
    ) {
        let digest = *blake3::hash(&body).as_bytes();
        prop_assert!(slices_record_join::is_joined_record(&digest, &body));

        let mut wrong_id = digest;
        wrong_id[flip_idx] ^= flip_mask;
        prop_assert_eq!(
            slices_record_join::check_join(&wrong_id, &verifying_key, &object_id, &body),
            Err(slices_record_join::JoinRefusal::EventIdMismatch)
        );
    }
}

#[test]
fn registry_has_unique_entries_and_exact_count() {
    let unique: BTreeSet<&str> = B_SLICE_REGISTRY.iter().copied().collect();
    assert_eq!(unique.len(), B_SLICE_REGISTRY.len());
    assert_eq!(B_SLICE_REGISTRY.len(), 26);
    assert!(B_SLICE_REGISTRY.contains(&"b16_fanout_budget"));
    assert!(B_SLICE_REGISTRY.contains(&"b25_local_reputation"));
    assert!(B_SLICE_REGISTRY.contains(&"b30_search_integrity"));
}
