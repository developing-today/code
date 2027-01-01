//! Pass-2 property-based tests for `cap_class` invariants and `cap_diff::subsumes`
//! cross-module order checks (`2027-01-01T09:05:17Z`, Refs #5999, Refs #13004).
//!
//! Covers:
//! - Shipped `CAP_CLASSES` table lookup bijection, uniqueness, and disclosing
//!   predicate (`disclosing() == !is_none()`).
//! - Fail-closed resolution for unknown, uppercase, and whitespace-padded class
//!   IDs.
//! - Registry `class_for_name` parity with `ProviderManifest::cap_class` and
//!   fail-closed `#5999 §2.4` no-prefix-guessing on unregistered sub-names.
//! - Reserved slot and `UNKNOWN_CAP_CLASS` tail invariants.
//! - Cross-module `cap_diff::subsumes` reflexivity, antisymmetry, `CLASS_NONE`
//!   bottom element, and `CLASS_UNKNOWN` non-subsumption.

use std::collections::BTreeSet;

use id_caps::cap_class::{
    CAP_CLASS_TABLE_VERSION, CAP_CLASSES, CLASS_FS_READ_ARBITRARY, CLASS_FS_SANDBOX, CLASS_NET_OUT,
    CLASS_NONE, CLASS_UNKNOWN, UNKNOWN_CAP_CLASS, cap_class, is_known_cap_class, resolve_cap_class,
};
use id_caps::cap_diff::subsumes;
use id_caps::world_caps::{CATALOG_ENTRIES, PROVIDER_REGISTRY};
use proptest::prelude::*;

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn prop_shipped_table_lookup_bijection_and_uniqueness(
        idx in 0usize..CAP_CLASSES.len(),
    ) {
        prop_assert!(CAP_CLASS_TABLE_VERSION >= 3);

        // Pairwise uniqueness across the shipped table.
        let unique_ids: BTreeSet<&str> = CAP_CLASSES.iter().map(|c| c.id).collect();
        prop_assert_eq!(unique_ids.len(), CAP_CLASSES.len());

        let entry = &CAP_CLASSES[idx];
        prop_assert!(!entry.id.is_empty());
        prop_assert!(entry
            .id
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b == b'.'));

        prop_assert_eq!(cap_class(entry.id), Some(entry));
        prop_assert_eq!(resolve_cap_class(entry.id), entry);
        prop_assert!(is_known_cap_class(entry.id));

        // Only CLASS_NONE is messageless; every other entry discloses with non-empty copy.
        prop_assert_eq!(entry.disclosing(), !entry.is_none());
        prop_assert!(!(entry.is_none() && entry.is_unknown()));
        if entry.disclosing() {
            prop_assert!(entry.message.is_some_and(|m| !m.trim().is_empty()));
        } else {
            prop_assert_eq!(entry.message, None);
            prop_assert_eq!(entry.id, CLASS_NONE);
        }
    }

    #[test]
    fn prop_unknown_class_ids_fail_closed_and_case_sensitive(
        idx in 0usize..CAP_CLASSES.len(),
        suffix in "[a-z0-9_-]{1,12}",
    ) {
        let known = CAP_CLASSES[idx].id;

        // Uppercase mutation is never matched as a known class.
        let upper = known.to_ascii_uppercase();
        prop_assert_eq!(cap_class(&upper), None);
        prop_assert!(!is_known_cap_class(&upper));
        prop_assert_eq!(resolve_cap_class(&upper), &UNKNOWN_CAP_CLASS);

        // Whitespace-padded mutation fails closed.
        let padded = format!(" {known} ");
        prop_assert_eq!(cap_class(&padded), None);
        prop_assert!(!is_known_cap_class(&padded));
        prop_assert_eq!(resolve_cap_class(&padded), &UNKNOWN_CAP_CLASS);

        // Arbitrary future class id fails closed to disclosing UNKNOWN_CAP_CLASS.
        let future_id = format!("future.class.{suffix}");
        prop_assume!(cap_class(&future_id).is_none());
        let resolved = resolve_cap_class(&future_id);
        prop_assert_eq!(resolved, &UNKNOWN_CAP_CLASS);
        prop_assert!(resolved.is_unknown());
        prop_assert!(resolved.disclosing());
        prop_assert!(!resolved.is_none());
        prop_assert!(!resolved.is_reserved());
    }

    #[test]
    fn prop_registry_class_for_name_matches_manifest_and_fails_closed(
        cat_idx in 0usize..CATALOG_ENTRIES.len(),
        unknown_suffix in "[a-z0-9_.-]{1,16}",
    ) {
        let entry = &CATALOG_ENTRIES[cat_idx];
        let from_manifest = entry.cap_class();
        let from_registry = PROVIDER_REGISTRY.class_for_name(entry.name);

        prop_assert_eq!(from_manifest, from_registry);
        prop_assert_eq!(from_manifest.id, entry.class);
        prop_assert!(is_known_cap_class(entry.class));
        prop_assert!(!from_manifest.is_unknown());

        let unknown_name = format!("unregistered.cap.{unknown_suffix}");
        prop_assume!(PROVIDER_REGISTRY.get(&unknown_name).is_none());
        prop_assert_eq!(
            PROVIDER_REGISTRY.class_for_name(&unknown_name),
            &UNKNOWN_CAP_CLASS
        );
    }

    #[test]
    fn prop_no_prefix_guessing_on_unregistered_variants_of_known_caps(
        cat_idx in 0usize..CATALOG_ENTRIES.len(),
        extra in "[a-z0-9]{1,10}",
    ) {
        let base_name = CATALOG_ENTRIES[cat_idx].name;
        let derived = format!("{base_name}.{extra}");
        prop_assume!(PROVIDER_REGISTRY.get(&derived).is_none());

        // Even a sub-name of a CLASS_NONE capability must fail closed to UNKNOWN_CAP_CLASS.
        let resolved = PROVIDER_REGISTRY.class_for_name(&derived);
        prop_assert_eq!(resolved, &UNKNOWN_CAP_CLASS);
        prop_assert!(resolved.disclosing());
    }

    #[test]
    fn prop_reserved_slots_and_unknown_tail_invariants(
        idx in 0usize..CAP_CLASSES.len(),
    ) {
        let last = CAP_CLASSES.last();
        prop_assert_eq!(last, Some(&UNKNOWN_CAP_CLASS));

        let entry = &CAP_CLASSES[idx];
        prop_assert_eq!(entry.is_reserved(), entry.reserved);

        let expected_reserved = matches!(
            entry.id,
            CLASS_FS_SANDBOX | CLASS_FS_READ_ARBITRARY | CLASS_NET_OUT
        );
        prop_assert_eq!(entry.is_reserved(), expected_reserved);
        if entry.is_reserved() {
            prop_assert!(entry.disclosing());
            prop_assert!(!entry.is_none());
            prop_assert!(!entry.is_unknown());
        }

        // CLASS_FS_READ_ARBITRARY still has zero registered providers in the catalog.
        prop_assert!(CATALOG_ENTRIES
            .iter()
            .all(|m| m.class != CLASS_FS_READ_ARBITRARY));
    }

    #[test]
    fn prop_cap_class_subsumption_unknown_and_none_boundaries(
        i in 0usize..CAP_CLASSES.len(),
        j in 0usize..CAP_CLASSES.len(),
    ) {
        let a = &CAP_CLASSES[i];
        let b = &CAP_CLASSES[j];

        // Reflexivity for every shipped class.
        prop_assert!(subsumes(a.id, a.id));

        // CLASS_NONE is subsumed by every class, but subsumes no disclosing class.
        prop_assert!(subsumes(a.id, CLASS_NONE));
        if b.disclosing() {
            prop_assert!(!subsumes(CLASS_NONE, b.id));
        }

        // CLASS_UNKNOWN is never subsumed by any distinct class.
        if !a.is_unknown() {
            prop_assert!(!subsumes(a.id, CLASS_UNKNOWN));
        }

        // Antisymmetry across distinct shipped classes.
        if a.id != b.id && subsumes(a.id, b.id) {
            prop_assert!(!subsumes(b.id, a.id));
        }
    }
}
