//! Property-based tests for `id_caps::cap_class` (#4403, #25105).
//!
//! Covers shipped class-table lookup, fail-closed resolution to
//! `UNKNOWN_CAP_CLASS`, case/whitespace exactness, table uniqueness, and
//! `ProviderRegistry::class_for_name` / `ProviderManifest::cap_class`
//! consistency.

use std::collections::BTreeSet;

use id_caps::cap_class::{
    CAP_CLASS_TABLE_VERSION, CAP_CLASSES, CLASS_NONE, CLASS_UNKNOWN, UNKNOWN_CAP_CLASS, cap_class,
    is_known_cap_class, resolve_cap_class,
};
use id_caps::world_caps::PROVIDER_REGISTRY;
use proptest::prelude::*;

fn known_class_ids() -> BTreeSet<&'static str> {
    CAP_CLASSES.iter().map(|entry| entry.id).collect()
}

fn known_provider_names() -> BTreeSet<&'static str> {
    PROVIDER_REGISTRY
        .entries()
        .iter()
        .map(|entry| entry.name)
        .collect()
}

#[test]
fn table_version_and_class_invariants_hold() {
    assert!(CAP_CLASS_TABLE_VERSION >= 3);
    assert!(!CAP_CLASSES.is_empty());

    let mut seen = BTreeSet::new();
    for entry in CAP_CLASSES {
        assert!(
            seen.insert(entry.id),
            "duplicate class id in CAP_CLASSES: {}",
            entry.id
        );
        assert_eq!(entry.disclosing(), !entry.is_none());
        assert_eq!(entry.is_none(), entry.id == CLASS_NONE);
        assert_eq!(entry.is_unknown(), entry.id == CLASS_UNKNOWN);
        assert_eq!(entry.is_reserved(), entry.reserved);
        if let Some(msg) = entry.message {
            assert!(!msg.trim().is_empty());
        }
    }

    assert!(UNKNOWN_CAP_CLASS.is_unknown());
    assert!(UNKNOWN_CAP_CLASS.disclosing());
    assert!(!UNKNOWN_CAP_CLASS.is_none());
    assert!(!UNKNOWN_CAP_CLASS.is_reserved());
}

proptest! {
    #[test]
    fn prop_known_class_lookup_and_resolve_roundtrip(idx in 0..CAP_CLASSES.len()) {
        let Some(entry) = CAP_CLASSES.get(idx) else {
            return Err(TestCaseError::fail("index out of bounds for CAP_CLASSES"));
        };
        prop_assert_eq!(cap_class(entry.id), Some(entry));
        prop_assert_eq!(resolve_cap_class(entry.id), entry);
        prop_assert!(is_known_cap_class(entry.id));
        prop_assert_eq!(entry.disclosing(), entry.message.is_some());
        prop_assert_eq!(entry.is_none(), entry.id == CLASS_NONE);
        prop_assert_eq!(entry.is_unknown(), entry.id == CLASS_UNKNOWN);
        prop_assert_eq!(entry.is_reserved(), entry.reserved);
    }

    #[test]
    fn prop_unknown_class_id_fails_closed(id in "[a-zA-Z0-9._:\\- ]{0,48}") {
        let known = known_class_ids();
        prop_assume!(!known.contains(id.as_str()));

        prop_assert_eq!(cap_class(&id), None);
        prop_assert!(!is_known_cap_class(&id));

        let resolved = resolve_cap_class(&id);
        prop_assert_eq!(resolved, &UNKNOWN_CAP_CLASS);
        prop_assert!(resolved.is_unknown());
        prop_assert!(resolved.disclosing());
        prop_assert!(!resolved.is_none());
    }

    #[test]
    fn prop_class_lookup_rejects_whitespace_and_prefix_padding(
        idx in 0..CAP_CLASSES.len(),
        pad_left in "[ \t]{0,3}",
        pad_right in "[ \t]{0,3}",
        extra_suffix in "[a-z0-9._]{0,6}",
    ) {
        prop_assume!(!pad_left.is_empty() || !pad_right.is_empty() || !extra_suffix.is_empty());
        let Some(entry) = CAP_CLASSES.get(idx) else {
            return Err(TestCaseError::fail("index out of bounds for CAP_CLASSES"));
        };
        let mutated = format!("{pad_left}{}{extra_suffix}{pad_right}", entry.id);
        let known = known_class_ids();
        prop_assume!(!known.contains(mutated.as_str()));

        prop_assert_eq!(cap_class(&mutated), None);
        prop_assert!(!is_known_cap_class(&mutated));
        prop_assert_eq!(resolve_cap_class(&mutated), &UNKNOWN_CAP_CLASS);
    }

    #[test]
    fn prop_distinct_table_indices_have_distinct_ids(
        i in 0..CAP_CLASSES.len(),
        j in 0..CAP_CLASSES.len(),
    ) {
        let (Some(a), Some(b)) = (CAP_CLASSES.get(i), CAP_CLASSES.get(j)) else {
            return Err(TestCaseError::fail("index out of bounds for CAP_CLASSES"));
        };
        prop_assert_eq!(i == j, a.id == b.id);
    }

    #[test]
    fn prop_registry_entries_resolve_consistently(
        idx in 0..PROVIDER_REGISTRY.entries().len(),
    ) {
        let Some(manifest) = PROVIDER_REGISTRY.entries().get(idx) else {
            return Err(TestCaseError::fail("index out of bounds for PROVIDER_REGISTRY"));
        };
        let via_manifest = manifest.cap_class();
        let via_registry = PROVIDER_REGISTRY.class_for_name(manifest.name);
        prop_assert_eq!(via_manifest, resolve_cap_class(manifest.class));
        prop_assert_eq!(via_registry, via_manifest);
        prop_assert!(is_known_cap_class(manifest.class));
    }

    #[test]
    fn prop_unregistered_provider_name_fails_closed(name in "[a-zA-Z0-9._:\\- ]{0,48}") {
        let known = known_provider_names();
        prop_assume!(!known.contains(name.as_str()));

        let resolved = PROVIDER_REGISTRY.class_for_name(&name);
        prop_assert_eq!(resolved, &UNKNOWN_CAP_CLASS);
        prop_assert!(resolved.is_unknown());
        prop_assert!(resolved.disclosing());
    }
}
