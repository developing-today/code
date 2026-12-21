#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeSet;

use id_caps::cap_class::{
    CAP_CLASS_TABLE_VERSION, CAP_CLASSES, CLASS_NET_OUT, CLASS_NONE, CLASS_UNKNOWN,
    UNKNOWN_CAP_CLASS, cap_class, resolve_cap_class,
};
use id_caps::world_caps::PROVIDER_REGISTRY;

#[test]
fn cap_classes_have_unique_ids_and_valid_disclosure_semantics() {
    assert!(CAP_CLASS_TABLE_VERSION >= 1);
    let mut ids = BTreeSet::new();
    for entry in CAP_CLASSES {
        assert!(ids.insert(entry.id), "duplicate cap class id: {}", entry.id);
        assert_eq!(entry.disclosing(), entry.message.is_some());
    }
    let none_class = cap_class(CLASS_NONE).unwrap();
    assert!(!none_class.disclosing());

    let net_out = cap_class(CLASS_NET_OUT).unwrap();
    assert!(net_out.disclosing());
}

#[test]
fn resolve_cap_class_fails_closed_to_unknown() {
    assert!(cap_class("nonexistent.class.v99").is_none());
    let resolved = resolve_cap_class("nonexistent.class.v99");
    assert_eq!(resolved.id, UNKNOWN_CAP_CLASS.id);
    assert_eq!(resolved.id, CLASS_UNKNOWN);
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
