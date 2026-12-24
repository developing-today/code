#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_caps::cap_class::{
    CAP_CLASS_TABLE_VERSION, CAP_CLASSES, CLASS_CHAT_READ, CLASS_NET_OUT, CLASS_NONE,
    UNKNOWN_CAP_CLASS, cap_class, resolve_cap_class,
};
use id_caps::world_caps::PROVIDER_REGISTRY;

#[test]
fn cap_class_lookup_and_fallback_to_unknown() {
    assert!(CAP_CLASS_TABLE_VERSION >= 1);
    assert!(!CAP_CLASSES.is_empty());

    let none = cap_class(CLASS_NONE).expect("CLASS_NONE must exist");
    assert!(!none.disclosing());

    let chat_read = cap_class(CLASS_CHAT_READ).expect("CLASS_CHAT_READ must exist");
    assert!(chat_read.disclosing());

    let net_out = cap_class(CLASS_NET_OUT).expect("CLASS_NET_OUT must exist");
    assert!(net_out.disclosing());

    assert!(cap_class("nonexistent.class").is_none());
    assert_eq!(resolve_cap_class("nonexistent.class"), &UNKNOWN_CAP_CLASS);
    assert!(UNKNOWN_CAP_CLASS.disclosing());
}

#[test]
fn provider_registry_maps_known_and_unknown_providers_to_classes() {
    for entry in PROVIDER_REGISTRY.entries() {
        let resolved = PROVIDER_REGISTRY.class_for_name(entry.name);
        assert_eq!(resolved, entry.cap_class());
        assert_eq!(resolved.id, entry.class);
    }
    assert_eq!(
        PROVIDER_REGISTRY.class_for_name("unknown.provider.xyz"),
        &UNKNOWN_CAP_CLASS
    );
}
