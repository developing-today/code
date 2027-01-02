//! Pass-3 property-based tests for `id_caps::cap_class` (#5999 §2, #13004).
//!
//! Pins shipped-table round-trip and predicate mutual-exclusion invariants,
//! fail-closed resolution for unregistered class IDs, strict rejection of
//! case/whitespace/prefix-guessing aliases, `CATALOG_ENTRIES` / `PROVIDER_REGISTRY`
//! consistency, idempotence of `resolve_cap_class`, and reserved-slot partition
//! invariants.

use std::collections::BTreeSet;

use id_caps::cap_class::{
    CAP_CLASS_TABLE_VERSION, CAP_CLASSES, CLASS_FS_READ_ARBITRARY, CLASS_FS_SANDBOX, CLASS_NET_OUT,
    CLASS_NONE, CLASS_UNKNOWN, UNKNOWN_CAP_CLASS, cap_class, is_known_cap_class,
    resolve_cap_class,
};
use id_caps::world_caps::{CATALOG_ENTRIES, PROVIDER_REGISTRY};
use proptest::prelude::*;

proptest! {
    #[test]
    fn prop_shipped_table_roundtrip_and_predicate_mutual_exclusion(
        idx in 0_usize..CAP_CLASSES.len(),
    ) {
        let entry = &CAP_CLASSES[idx];
        prop_assert_eq!(cap_class(entry.id), Some(entry));
        prop_assert_eq!(resolve_cap_class(entry.id), entry);
        prop_assert!(is_known_cap_class(entry.id));

        prop_assert_eq!(entry.disclosing(), !entry.is_none());
        let flag_count = usize::from(entry.is_none())
            + usize::from(entry.is_unknown())
            + usize::from(entry.is_reserved());
        prop_assert!(flag_count <= 1);

        if entry.disclosing() {
            let Some(msg) = entry.message else {
                return Err(TestCaseError::fail("disclosing class must carry a message"));
            };
            prop_assert!(!msg.trim().is_empty());
            prop_assert!(msg.ends_with('.'));
        } else {
            prop_assert!(entry.message.is_none());
            prop_assert_eq!(entry.id, CLASS_NONE);
        }
    }

    #[test]
    fn prop_unregistered_class_ids_always_fail_closed_to_unknown(
        id in "[a-zA-Z0-9._\\- ]{0,40}",
    ) {
        let in_table = CAP_CLASSES.iter().any(|c| c.id == id);
        if !in_table {
            prop_assert_eq!(cap_class(&id), None);
            prop_assert!(!is_known_cap_class(&id));
            let resolved = resolve_cap_class(&id);
            prop_assert_eq!(resolved, &UNKNOWN_CAP_CLASS);
            prop_assert!(resolved.disclosing());
            prop_assert!(resolved.is_unknown());
            prop_assert!(!resolved.is_none());
            prop_assert!(!resolved.is_reserved());
        }
    }

    #[test]
    fn prop_case_whitespace_and_prefix_mutations_never_alias_known_classes(
        idx in 0_usize..CAP_CLASSES.len(),
        suffix in "[a-z]{1,8}",
    ) {
        let entry = &CAP_CLASSES[idx];

        let upper = entry.id.to_ascii_uppercase();
        prop_assert_ne!(&upper, entry.id);
        prop_assert_eq!(cap_class(&upper), None);
        prop_assert_eq!(resolve_cap_class(&upper), &UNKNOWN_CAP_CLASS);

        let lead_ws = format!(" {}", entry.id);
        let trail_ws = format!("{} ", entry.id);
        prop_assert_eq!(cap_class(&lead_ws), None);
        prop_assert_eq!(cap_class(&trail_ws), None);
        prop_assert_eq!(resolve_cap_class(&lead_ws), &UNKNOWN_CAP_CLASS);
        prop_assert_eq!(resolve_cap_class(&trail_ws), &UNKNOWN_CAP_CLASS);

        let extended = format!("{}.{suffix}", entry.id);
        if !CAP_CLASSES.iter().any(|c| c.id == extended) {
            prop_assert_eq!(cap_class(&extended), None);
            prop_assert_eq!(resolve_cap_class(&extended), &UNKNOWN_CAP_CLASS);
        }
    }

    #[test]
    fn prop_catalog_entries_resolve_consistently_via_manifest_and_registry(
        idx in 0_usize..CATALOG_ENTRIES.len(),
    ) {
        let entry = &CATALOG_ENTRIES[idx];
        prop_assert!(is_known_cap_class(entry.class));
        let via_manifest = entry.cap_class();
        let via_registry = PROVIDER_REGISTRY.class_for_name(entry.name);
        prop_assert_eq!(via_manifest.id, entry.class);
        prop_assert_eq!(via_registry, via_manifest);
        prop_assert!(!via_manifest.is_unknown());
    }

    #[test]
    fn prop_unregistered_provider_names_fail_closed_to_unknown_and_disclosing(
        name in "[a-zA-Z0-9._\\- ]{0,40}",
    ) {
        if PROVIDER_REGISTRY.get(&name).is_none() {
            let resolved = PROVIDER_REGISTRY.class_for_name(&name);
            prop_assert_eq!(resolved, &UNKNOWN_CAP_CLASS);
            prop_assert!(resolved.disclosing());
            prop_assert!(resolved.is_unknown());
        }
    }

    #[test]
    fn prop_resolve_cap_class_is_idempotent_on_all_inputs(
        input in prop_oneof![
            (0_usize..CAP_CLASSES.len()).prop_map(|i| CAP_CLASSES[i].id.to_owned()),
            "[a-zA-Z0-9._\\-]{0,32}",
        ],
    ) {
        let first = resolve_cap_class(&input);
        let second = resolve_cap_class(first.id);
        prop_assert_eq!(first, second);
        prop_assert!(is_known_cap_class(first.id));
    }

    #[test]
    fn prop_table_version_uniqueness_and_reserved_partition(
        _unit in Just(()),
    ) {
        prop_assert_eq!(CAP_CLASS_TABLE_VERSION, 3);
        let unique_ids: BTreeSet<&str> = CAP_CLASSES.iter().map(|c| c.id).collect();
        prop_assert_eq!(unique_ids.len(), CAP_CLASSES.len());

        let non_disclosing: Vec<&str> = CAP_CLASSES
            .iter()
            .filter(|c| !c.disclosing())
            .map(|c| c.id)
            .collect();
        prop_assert_eq!(non_disclosing, vec![CLASS_NONE]);

        let unknowns: Vec<&str> = CAP_CLASSES
            .iter()
            .filter(|c| c.is_unknown())
            .map(|c| c.id)
            .collect();
        prop_assert_eq!(unknowns, vec![CLASS_UNKNOWN]);

        let reserved: BTreeSet<&str> = CAP_CLASSES
            .iter()
            .filter(|c| c.is_reserved())
            .map(|c| c.id)
            .collect();
        let expected_reserved: BTreeSet<&str> =
            [CLASS_FS_SANDBOX, CLASS_FS_READ_ARBITRARY, CLASS_NET_OUT]
                .into_iter()
                .collect();
        prop_assert_eq!(reserved, expected_reserved);
    }
}
