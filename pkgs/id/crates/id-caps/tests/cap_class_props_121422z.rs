//! Property-based tests for `id_caps::cap_class` class table invariants,
//! fail-closed resolution, and `ProviderRegistry` alignment.

use std::collections::BTreeSet;

use id_caps::cap_class::{
    CAP_CLASS_TABLE_VERSION, CAP_CLASSES, CLASS_FS_READ_ARBITRARY, CLASS_FS_SANDBOX, CLASS_NET_OUT,
    CLASS_NONE, CLASS_UNKNOWN, UNKNOWN_CAP_CLASS, cap_class, resolve_cap_class,
};
use id_caps::world_caps::PROVIDER_REGISTRY;
use proptest::prelude::*;

fn known_class_ids() -> BTreeSet<&'static str> {
    CAP_CLASSES.iter().map(|c| c.id).collect()
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn prop_known_classes_resolve_exactly_and_match_disclosing_contract(
        idx in 0usize..CAP_CLASSES.len(),
    ) {
        let entry = &CAP_CLASSES[idx];
        prop_assert_eq!(cap_class(entry.id), Some(entry));
        prop_assert_eq!(resolve_cap_class(entry.id), entry);
        prop_assert_eq!(resolve_cap_class(resolve_cap_class(entry.id).id), entry);

        if entry.id == CLASS_NONE {
            prop_assert!(!entry.disclosing());
            prop_assert!(entry.message.is_none());
            prop_assert!(!entry.reserved);
        } else {
            prop_assert!(entry.disclosing());
            prop_assert!(entry.message.is_some());
            if let Some(msg) = entry.message {
                prop_assert!(!msg.trim().is_empty());
            }
        }
    }

    #[test]
    fn prop_unknown_class_ids_fail_closed_to_unknown_cap_class(
        candidate in "([a-zA-Z0-9_\\.\\- ]{0,32})",
    ) {
        let known = known_class_ids();
        if known.contains(candidate.as_str()) {
            prop_assert!(cap_class(&candidate).is_some());
        } else {
            prop_assert!(cap_class(&candidate).is_none());
            let resolved = resolve_cap_class(&candidate);
            prop_assert_eq!(resolved, &UNKNOWN_CAP_CLASS);
            prop_assert_eq!(resolved.id, CLASS_UNKNOWN);
            prop_assert!(resolved.disclosing());
            prop_assert!(!resolved.reserved);
        }
    }

    #[test]
    fn prop_mutated_known_class_ids_never_prefix_match(
        idx in 0usize..CAP_CLASSES.len(),
        suffix in "[a-z0-9_]{1,8}",
        prepend_space in any::<bool>(),
    ) {
        let base_id = CAP_CLASSES[idx].id;
        let mutated = if prepend_space {
            format!(" {base_id}")
        } else {
            format!("{base_id}.{suffix}")
        };
        let known = known_class_ids();
        if !known.contains(mutated.as_str()) {
            prop_assert!(cap_class(&mutated).is_none());
            prop_assert_eq!(resolve_cap_class(&mutated), &UNKNOWN_CAP_CLASS);
        }
    }

    #[test]
    fn prop_provider_registry_class_for_name_aligns_or_fails_closed(
        unregistered in "[a-z]{3,8}\\.unregistered\\.[a-z0-9]{2,8}",
    ) {
        prop_assert_eq!(PROVIDER_REGISTRY.get(&unregistered), None);
        let fallback = PROVIDER_REGISTRY.class_for_name(&unregistered);
        prop_assert_eq!(fallback, &UNKNOWN_CAP_CLASS);
        prop_assert_eq!(fallback.id, CLASS_UNKNOWN);
        prop_assert!(fallback.disclosing());

        for manifest in PROVIDER_REGISTRY.entries() {
            let resolved = PROVIDER_REGISTRY.class_for_name(manifest.name);
            prop_assert_eq!(resolved, manifest.cap_class());
            prop_assert_eq!(resolved, resolve_cap_class(manifest.class));
        }
    }

    #[test]
    fn prop_table_version_uniqueness_and_reserved_partition(
        _unit in Just(()),
    ) {
        prop_assert_eq!(CAP_CLASS_TABLE_VERSION, 3);
        let ids = known_class_ids();
        prop_assert_eq!(ids.len(), CAP_CLASSES.len());
        prop_assert!(ids.contains(CLASS_NONE));
        prop_assert!(ids.contains(CLASS_UNKNOWN));

        let reserved_ids: BTreeSet<&str> = CAP_CLASSES
            .iter()
            .filter(|c| c.reserved)
            .map(|c| c.id)
            .collect();
        let expected_reserved = BTreeSet::from([
            CLASS_FS_SANDBOX,
            CLASS_FS_READ_ARBITRARY,
            CLASS_NET_OUT,
        ]);
        prop_assert_eq!(reserved_ids, expected_reserved);
    }
}
