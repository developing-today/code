//! Property-based tests for [`id_caps::cap_class`] (Run `190006z`).
//!
//! Verifies capability class table uniqueness, fail-closed lookup semantics
//! (#5999 §2.4), prefix-guessing rejection, reserved class partitioning, and
//! [`id_caps::world_caps::PROVIDER_REGISTRY`] alignment.

use std::collections::BTreeSet;

use id_caps::cap_class::{
    CAP_CLASSES, CAP_CLASS_TABLE_VERSION, CLASS_FS_READ_ARBITRARY, CLASS_FS_SANDBOX,
    CLASS_NET_OUT, CLASS_NONE, CLASS_UNKNOWN, UNKNOWN_CAP_CLASS, cap_class, is_known_cap_class,
    resolve_cap_class,
};
use id_caps::world_caps::PROVIDER_REGISTRY;
use proptest::prelude::*;

fn known_ids_set() -> BTreeSet<&'static str> {
    CAP_CLASSES.iter().map(|c| c.id).collect()
}

fn arb_suffix() -> impl Strategy<Value = String> {
    "[a-z0-9._-]{1,12}"
}

proptest! {
    #[test]
    fn cap_class_table_entry_invariants_hold(idx in 0usize..CAP_CLASSES.len()) {
        let Some(entry) = CAP_CLASSES.get(idx) else {
            return Err(TestCaseError::fail("index out of bounds for CAP_CLASSES"));
        };

        prop_assert!(!entry.id.is_empty());
        prop_assert_eq!(cap_class(entry.id), Some(entry));
        prop_assert_eq!(resolve_cap_class(entry.id), entry);
        prop_assert!(is_known_cap_class(entry.id));

        prop_assert_eq!(entry.is_none(), entry.id == CLASS_NONE);
        prop_assert_eq!(entry.is_unknown(), entry.id == CLASS_UNKNOWN);
        prop_assert_eq!(entry.disclosing(), !entry.is_none());
        prop_assert_eq!(entry.disclosing(), entry.message.is_some());
        prop_assert_eq!(entry.is_reserved(), entry.reserved);

        if entry.is_reserved() {
            prop_assert!(entry.disclosing());
            prop_assert!(!entry.is_none());
            prop_assert!(!entry.is_unknown());
            prop_assert!(matches!(
                entry.id,
                CLASS_FS_SANDBOX | CLASS_FS_READ_ARBITRARY | CLASS_NET_OUT
            ));
        }
    }

    #[test]
    fn unknown_class_ids_fail_closed(raw in "[a-zA-Z0-9._:/ -]{0,40}") {
        let known = known_ids_set();
        prop_assume!(!known.contains(raw.as_str()));

        prop_assert!(cap_class(&raw).is_none());
        prop_assert!(!is_known_cap_class(&raw));

        let resolved = resolve_cap_class(&raw);
        prop_assert_eq!(resolved, &UNKNOWN_CAP_CLASS);
        prop_assert!(resolved.is_unknown());
        prop_assert!(resolved.disclosing());
        prop_assert!(!resolved.is_none());
        prop_assert!(!resolved.is_reserved());
    }

    #[test]
    fn mutated_known_class_ids_never_prefix_match(
        idx in 0usize..CAP_CLASSES.len(),
        suffix in arb_suffix(),
    ) {
        let Some(entry) = CAP_CLASSES.get(idx) else {
            return Err(TestCaseError::fail("index out of bounds for CAP_CLASSES"));
        };
        let known = known_ids_set();
        let candidate = format!("{}.{suffix}", entry.id);
        prop_assume!(!known.contains(candidate.as_str()));

        prop_assert!(cap_class(&candidate).is_none());
        prop_assert!(!is_known_cap_class(&candidate));
        prop_assert_eq!(resolve_cap_class(&candidate), &UNKNOWN_CAP_CLASS);
    }

    #[test]
    fn provider_registry_entries_resolve_consistently(
        idx in 0usize..PROVIDER_REGISTRY.entries().len(),
    ) {
        let Some(manifest) = PROVIDER_REGISTRY.entries().get(idx) else {
            return Err(TestCaseError::fail("index out of bounds for PROVIDER_REGISTRY"));
        };

        let via_manifest = manifest.cap_class();
        let via_registry = PROVIDER_REGISTRY.class_for_name(manifest.name);
        let via_resolve = resolve_cap_class(manifest.class);

        prop_assert_eq!(via_manifest, via_registry);
        prop_assert_eq!(via_manifest, via_resolve);
        prop_assert!(is_known_cap_class(manifest.class));
        prop_assert!(!via_manifest.is_unknown());
    }

    #[test]
    fn unregistered_provider_names_fail_closed(raw in "[a-z0-9._-]{1,32}") {
        prop_assume!(PROVIDER_REGISTRY.get(&raw).is_none());
        prop_assert_eq!(PROVIDER_REGISTRY.class_for_name(&raw), &UNKNOWN_CAP_CLASS);
    }
}

#[test]
fn cap_class_table_has_unique_ids_and_expected_version() {
    assert!(CAP_CLASS_TABLE_VERSION >= 3);
    let unique: BTreeSet<&'static str> = known_ids_set();
    assert_eq!(unique.len(), CAP_CLASSES.len());
    assert!(unique.contains(CLASS_NONE));
    assert!(unique.contains(CLASS_UNKNOWN));
    assert!(unique.contains(CLASS_FS_SANDBOX));
    assert!(unique.contains(CLASS_FS_READ_ARBITRARY));
    assert!(unique.contains(CLASS_NET_OUT));
}
