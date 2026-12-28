//! Property-based audit tests for `id_worlds::world_export` (Run 20261227-233505).

use std::collections::BTreeSet;

use id_worlds::world::ReplicationCursor;
use id_worlds::world_export::{
    CustodySet, EXPORT_FORMAT, ExportManifest, ExportSetKind, VerifiedExportSet, check_set_chain,
    journal_digest_bytes, prune_export_sets,
};
use proptest::prelude::*;

fn arb_ident() -> impl Strategy<Value = String> {
    "[a-z0-9._-]{1,16}"
}

fn arb_custody_sets() -> impl Strategy<Value = Vec<CustodySet>> {
    prop::collection::vec(
        (
            arb_ident(),
            prop_oneof![
                Just(ExportSetKind::Snapshot),
                Just(ExportSetKind::Incremental)
            ],
            0_u64..12,
            0_u64..12,
        ),
        0..14,
    )
    .prop_map(|raw| {
        raw.into_iter()
            .enumerate()
            .map(
                |(idx, (stem, set_kind, base_ordinal, entries))| CustodySet {
                    name: format!("{idx:02}-{stem}.export"),
                    set_kind,
                    base_ordinal,
                    entries,
                },
            )
            .collect()
    })
}

fn build_valid_chain(
    world: &str,
    source: &str,
    header_version: u32,
    steps: &[(u64, [u8; 32])],
) -> Vec<VerifiedExportSet> {
    let mut chain = Vec::with_capacity(steps.len());
    let mut prev_entries = 0_u64;
    let mut prev_cursor = ReplicationCursor {
        ordinal: 0,
        digest: [0_u8; 32],
    };
    for (idx, (delta, next_digest)) in steps.iter().enumerate() {
        let base_ordinal = if idx == 0 { 0 } else { prev_entries };
        let entries = base_ordinal.saturating_add(*delta);
        let cursor_after = ReplicationCursor {
            ordinal: entries,
            digest: *next_digest,
        };
        let set_kind = if idx == 0 {
            ExportSetKind::Snapshot
        } else {
            ExportSetKind::Incremental
        };
        let manifest = ExportManifest {
            format: EXPORT_FORMAT.to_owned(),
            world: world.to_owned(),
            source: source.to_owned(),
            header_version,
            entries,
            journal_digest: journal_digest_bytes(&next_digest[..]),
            nonce: format!("nonce-{idx}"),
            set_kind,
            base_ordinal,
        };
        chain.push(VerifiedExportSet {
            manifest,
            cursor_before: prev_cursor,
            cursor_after,
        });
        prev_entries = entries;
        prev_cursor = cursor_after;
    }
    chain
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(128))]

    #[test]
    fn journal_digest_bytes_is_64_char_lowercase_hex_and_sensitive_to_changes(
        data in prop::collection::vec(any::<u8>(), 0..256),
        extra in any::<u8>(),
    ) {
        let digest_a = journal_digest_bytes(&data);
        let digest_b = journal_digest_bytes(&data);
        prop_assert_eq!(&digest_a, &digest_b);
        prop_assert_eq!(digest_a.len(), 64);
        prop_assert!(
            digest_a
                .bytes()
                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
        );

        let mut extended = data;
        extended.push(extra);
        let digest_extended = journal_digest_bytes(&extended);
        prop_assert_ne!(digest_a, digest_extended);
    }

    #[test]
    fn check_set_chain_accepts_valid_chains_and_rejects_empty(
        world in arb_ident(),
        source in arb_ident(),
        header_version in any::<u32>(),
        steps in prop::collection::vec((0_u64..100, any::<[u8; 32]>()), 1..6),
    ) {
        prop_assert!(check_set_chain(&[]).is_err());
        let chain = build_valid_chain(&world, &source, header_version, &steps);
        prop_assert!(check_set_chain(&chain).is_ok());
    }

    #[test]
    fn check_set_chain_rejects_mismatched_metadata_ordinal_or_digest(
        world in arb_ident(),
        source in arb_ident(),
        header_version in any::<u32>(),
        steps in prop::collection::vec((1_u64..50, any::<[u8; 32]>()), 2..5),
        mutation_kind in 0_u8..5,
    ) {
        let mut chain = build_valid_chain(&world, &source, header_version, &steps);
        let second = chain
            .get_mut(1)
            .ok_or_else(|| TestCaseError::fail("chain has at least two elements"))?;
        match mutation_kind {
            0 => second.manifest.world.push_str("-other"),
            1 => second.manifest.source.push_str("-other"),
            2 => second.manifest.header_version = second.manifest.header_version.wrapping_add(1),
            3 => second.manifest.base_ordinal = second.manifest.base_ordinal.wrapping_add(1),
            _ => second.cursor_before.digest[0] ^= 0xff,
        }
        prop_assert!(check_set_chain(&chain).is_err());
    }

    #[test]
    fn prune_export_sets_keep_zero_matches_keep_one_and_never_deletes_malformed(
        sets in arb_custody_sets(),
        keep_snapshots in 0_usize..6,
    ) {
        let keep_zero = prune_export_sets(&sets, 0);
        let keep_one = prune_export_sets(&sets, 1);
        prop_assert_eq!(keep_zero, keep_one);

        let pruned = prune_export_sets(&sets, keep_snapshots);
        let mut sorted_pruned = pruned.clone();
        sorted_pruned.sort();
        prop_assert_eq!(&pruned, &sorted_pruned);

        let malformed_names: BTreeSet<&str> = sets
            .iter()
            .filter(|set| set.entries < set.base_ordinal)
            .map(|set| set.name.as_str())
            .collect();
        for name in &pruned {
            prop_assert!(
                !malformed_names.contains(name.as_str()),
                "malformed set {name} must never be auto-deleted"
            );
        }
    }

    #[test]
    fn prune_export_sets_is_monotonic_in_keep_snapshots(
        sets in arb_custody_sets(),
        k_small in 1_usize..4,
        k_delta in 0_usize..4,
    ) {
        let k_large = k_small.saturating_add(k_delta);
        let pruned_small: BTreeSet<String> = prune_export_sets(&sets, k_small).into_iter().collect();
        let pruned_large: BTreeSet<String> = prune_export_sets(&sets, k_large).into_iter().collect();
        prop_assert!(
            pruned_large.is_subset(&pruned_small),
            "keeping more snapshots ({k_large}) deleted something not deleted at {k_small}"
        );
    }
}
