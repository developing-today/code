//! Property-based audit tests for [`id_sync::federation::slices`].
//!
//! Covers:
//! - [`B_SLICE_REGISTRY`] cardinality (`26`), strict ascending `bNN_` numeric
//!   ordering, uniqueness, and lowercase ASCII Rust identifier formatting.
//! - Unique 3-character `bNN` slice-prefix mapping across all entries.
//! - JSON and postcard round-trip fidelity for arbitrary ordered subsets of
//!   [`B_SLICE_REGISTRY`].
//! - Behavioral identity between the re-exported
//!   [`id_sync::federation::slices::record_join`] path and
//!   [`id_sync::federation::record_join`].
//!
//! Refs #10160, #12232, #12279, #4406.

use std::collections::HashSet;

use id_sync::federation::record_join as parent_record_join;
use id_sync::federation::slices::{B_SLICE_REGISTRY, record_join as reexported_record_join};
use proptest::prelude::*;

fn parse_slice_number(name: &str) -> Option<u8> {
    let rest = name.strip_prefix('b')?;
    let digits = rest.get(..2)?;
    let after = rest.get(2..3)?;
    if after != "_" || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    digits.parse::<u8>().ok()
}

proptest! {
    #[test]
    fn prop_b_slice_registry_entries_are_strictly_ascending_unique_and_well_formed(
        i in 0usize..26usize,
        j in 0usize..26usize,
    ) {
        prop_assert_eq!(B_SLICE_REGISTRY.len(), 26);

        let entry_i = B_SLICE_REGISTRY.get(i).copied().unwrap_or("");
        let entry_j = B_SLICE_REGISTRY.get(j).copied().unwrap_or("");
        prop_assert!(!entry_i.is_empty());
        prop_assert!(
            entry_i
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
        );

        let num_i = parse_slice_number(entry_i);
        let num_j = parse_slice_number(entry_j);
        prop_assert!(num_i.is_some());
        prop_assert!(num_j.is_some());

        if let (Some(ni), Some(nj)) = (num_i, num_j) {
            if i < j {
                prop_assert!(ni < nj);
                prop_assert_ne!(entry_i, entry_j);
            } else if i > j {
                prop_assert!(ni > nj);
                prop_assert_ne!(entry_i, entry_j);
            } else {
                prop_assert_eq!(ni, nj);
                prop_assert_eq!(entry_i, entry_j);
            }
        }
    }

    #[test]
    fn prop_b_slice_registry_prefix_uniqueness_and_reserved_gaps(
        idx in 0usize..26usize,
        gap_num in prop_oneof![10u8..=14u8, Just(26u8)],
    ) {
        let entry = B_SLICE_REGISTRY.get(idx).copied().unwrap_or("");
        let prefix = entry.get(..3).unwrap_or("");
        let matching = B_SLICE_REGISTRY
            .iter()
            .filter(|name| name.starts_with(prefix))
            .count();
        prop_assert_eq!(matching, 1);

        let unique_names: HashSet<&str> = B_SLICE_REGISTRY.iter().copied().collect();
        prop_assert_eq!(unique_names.len(), B_SLICE_REGISTRY.len());

        let gap_prefix = format!("b{gap_num:02}_");
        prop_assert!(
            !B_SLICE_REGISTRY.iter().any(|name| name.starts_with(&gap_prefix)),
            "unexpected slice in reserved gap {gap_prefix}"
        );
    }

    #[test]
    fn prop_b_slice_registry_subsets_roundtrip_json_and_postcard(
        indices in prop::collection::vec(0usize..26usize, 0..=26),
    ) {
        let subset: Vec<String> = indices
            .into_iter()
            .filter_map(|i| B_SLICE_REGISTRY.get(i).map(|s| (*s).to_owned()))
            .collect();

        let json_res = serde_json::to_vec(&subset);
        prop_assert!(json_res.is_ok());
        if let Ok(bytes) = json_res {
            let decoded = serde_json::from_slice::<Vec<String>>(&bytes);
            prop_assert!(decoded.is_ok());
            if let Ok(out) = decoded {
                prop_assert_eq!(out, subset.clone());
            }
        }

        let pc_res = postcard::to_allocvec(&subset);
        prop_assert!(pc_res.is_ok());
        if let Ok(bytes) = pc_res {
            let decoded = postcard::from_bytes::<Vec<String>>(&bytes);
            prop_assert!(decoded.is_ok());
            if let Ok(out) = decoded {
                prop_assert_eq!(out, subset);
            }
        }
    }

    #[test]
    fn prop_reexported_record_join_matches_parent_module_on_arbitrary_inputs(
        event_id in any::<[u8; 32]>(),
        body in prop::collection::vec(any::<u8>(), 0..=96),
    ) {
        let via_parent = parent_record_join::is_joined_record(&event_id, &body);
        let via_slices = reexported_record_join::is_joined_record(&event_id, &body);
        prop_assert_eq!(via_parent, via_slices);
    }
}
