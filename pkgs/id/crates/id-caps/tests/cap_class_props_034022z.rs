//! Property-based tests for `id_caps::cap_class` (#5958, #5960, #5999,
//! #12921, #13004).

use std::collections::BTreeSet;

use id_caps::cap_class::{
    CAP_CLASS_TABLE_VERSION, CAP_CLASSES, CLASS_NONE, CLASS_UNKNOWN, UNKNOWN_CAP_CLASS, cap_class,
    is_known_cap_class, resolve_cap_class,
};
use id_caps::world_caps::PROVIDER_REGISTRY;
use proptest::prelude::*;

fn known_ids() -> BTreeSet<&'static str> {
    CAP_CLASSES.iter().map(|c| c.id).collect()
}

#[test]
fn shipped_class_table_satisfies_core_invariants() {
    assert_eq!(CAP_CLASS_TABLE_VERSION, 3);
    assert!(!CAP_CLASSES.is_empty());

    let ids = known_ids();
    assert_eq!(ids.len(), CAP_CLASSES.len());
    assert!(ids.contains(CLASS_NONE));
    assert!(ids.contains(CLASS_UNKNOWN));

    for class in CAP_CLASSES {
        assert!(!class.id.is_empty());
        assert_eq!(class.id, class.id.trim());
        assert_eq!(class.is_none(), class.id == CLASS_NONE);
        assert_eq!(class.is_unknown(), class.id == CLASS_UNKNOWN);
        assert_eq!(class.is_reserved(), class.reserved);
        assert_eq!(class.disclosing(), class.message.is_some());

        if class.is_none() {
            assert!(!class.disclosing());
            assert!(!class.is_reserved());
        } else {
            assert!(class.disclosing());
            if let Some(msg) = class.message {
                assert!(!msg.trim().is_empty());
            }
        }
    }

    assert!(UNKNOWN_CAP_CLASS.disclosing());
    assert!(UNKNOWN_CAP_CLASS.is_unknown());
    assert!(!UNKNOWN_CAP_CLASS.is_none());
    assert!(!UNKNOWN_CAP_CLASS.is_reserved());
}

proptest! {
    #[test]
    fn prop_known_class_lookup_and_resolve_agree(idx in 0usize..CAP_CLASSES.len()) {
        if let Some(expected) = CAP_CLASSES.get(idx) {
            prop_assert!(is_known_cap_class(expected.id));
            prop_assert_eq!(cap_class(expected.id), Some(expected));
            prop_assert_eq!(resolve_cap_class(expected.id), expected);
            prop_assert_eq!(resolve_cap_class(expected.id).disclosing(), expected.message.is_some());
        } else {
            return Err(TestCaseError::fail("index within CAP_CLASSES.len() must exist"));
        }
    }

    #[test]
    fn prop_unknown_ids_fail_closed_to_unknown_cap_class(candidate in "\\PC{0,64}") {
        let known = known_ids();
        prop_assume!(!known.contains(candidate.as_str()));

        prop_assert!(!is_known_cap_class(&candidate));
        prop_assert_eq!(cap_class(&candidate), None);
        let resolved = resolve_cap_class(&candidate);
        prop_assert_eq!(resolved, &UNKNOWN_CAP_CLASS);
        prop_assert!(resolved.disclosing());
        prop_assert!(resolved.is_unknown());
        prop_assert!(!resolved.is_none());
        prop_assert!(!resolved.is_reserved());
    }

    #[test]
    fn prop_prefix_and_case_perturbations_of_known_ids_fail_closed(
        idx in 0usize..CAP_CLASSES.len(),
        suffix in "[a-z0-9._-]{1,12}",
    ) {
        if let Some(class) = CAP_CLASSES.get(idx) {
            let known = known_ids();

            let extended = format!("{}.{suffix}", class.id);
            if !known.contains(extended.as_str()) {
                prop_assert!(!is_known_cap_class(&extended));
                prop_assert_eq!(resolve_cap_class(&extended), &UNKNOWN_CAP_CLASS);
            }

            let padded = format!(" {} ", class.id);
            prop_assert!(!is_known_cap_class(&padded));
            prop_assert_eq!(resolve_cap_class(&padded), &UNKNOWN_CAP_CLASS);

            let upper = class.id.to_ascii_uppercase();
            if upper != class.id {
                prop_assert!(!is_known_cap_class(&upper));
                prop_assert_eq!(resolve_cap_class(&upper), &UNKNOWN_CAP_CLASS);
            }
        } else {
            return Err(TestCaseError::fail("index within CAP_CLASSES.len() must exist"));
        }
    }

    #[test]
    fn prop_provider_registry_class_for_name_fails_closed_for_unregistered(
        name in "[a-z][a-z0-9._-]{1,32}"
    ) {
        prop_assume!(PROVIDER_REGISTRY.get(&name).is_none());
        let resolved = PROVIDER_REGISTRY.class_for_name(&name);
        prop_assert_eq!(resolved, &UNKNOWN_CAP_CLASS);
        prop_assert!(resolved.disclosing());
        prop_assert!(resolved.is_unknown());
    }
}

#[test]
fn provider_registry_entries_match_manifest_cap_class() {
    for entry in PROVIDER_REGISTRY.entries() {
        assert_eq!(
            PROVIDER_REGISTRY.class_for_name(entry.name),
            entry.cap_class()
        );
        assert!(is_known_cap_class(entry.class));
        assert!(!entry.cap_class().is_unknown());
    }
}
