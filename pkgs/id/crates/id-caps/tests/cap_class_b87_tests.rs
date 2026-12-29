#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeSet;

use id_caps::cap_class::{
    CAP_CLASS_TABLE_VERSION, CAP_CLASSES, CLASS_CHAT_READ, CLASS_NET_OUT, CLASS_NONE,
    CLASS_UNKNOWN, CLASS_WORLD_PRESENCE, UNKNOWN_CAP_CLASS, cap_class, resolve_cap_class,
};
use id_caps::world_caps::PROVIDER_REGISTRY;

#[test]
fn class_table_ids_are_unique_and_versioned() {
    assert!(CAP_CLASS_TABLE_VERSION >= 1);
    let mut seen = BTreeSet::new();
    for entry in CAP_CLASSES {
        assert!(seen.insert(entry.id), "duplicate class id: {}", entry.id);
    }
    assert!(seen.contains(CLASS_NONE));
    assert!(seen.contains(CLASS_WORLD_PRESENCE));
    assert!(seen.contains(CLASS_CHAT_READ));
    assert!(seen.contains(CLASS_NET_OUT));
}

#[test]
fn known_classes_resolve_with_expected_disclosure() {
    let none = cap_class(CLASS_NONE).unwrap();
    assert!(!none.disclosing());

    let net = cap_class(CLASS_NET_OUT).unwrap();
    assert!(net.disclosing());
    assert!(net.message.is_some());
    assert_eq!(resolve_cap_class(CLASS_NET_OUT).id, CLASS_NET_OUT);
}

#[test]
fn unknown_class_id_falls_back_to_unknown_cap_class() {
    assert!(cap_class("nonexistent.class.b87").is_none());
    let resolved = resolve_cap_class("nonexistent.class.b87");
    assert_eq!(resolved.id, CLASS_UNKNOWN);
    assert_eq!(resolved.id, UNKNOWN_CAP_CLASS.id);
    assert!(resolved.disclosing());
}

#[test]
fn provider_registry_class_for_name_fails_closed_for_unregistered_names() {
    let unknown = PROVIDER_REGISTRY.class_for_name("totally.unregistered.provider");
    assert_eq!(unknown.id, CLASS_UNKNOWN);

    for manifest in PROVIDER_REGISTRY.entries() {
        let resolved = PROVIDER_REGISTRY.class_for_name(manifest.name);
        assert_eq!(resolved.id, manifest.cap_class().id);
    }
}
