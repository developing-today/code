#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_caps::cap_class::{
    CAP_CLASSES, CAP_CLASS_TABLE_VERSION, CLASS_CHAT_READ, CLASS_NET_OUT, CLASS_NONE,
    CLASS_UNKNOWN, UNKNOWN_CAP_CLASS, cap_class, resolve_cap_class,
};

#[test]
fn table_version_and_known_classes_are_resolvable() {
    assert!(CAP_CLASS_TABLE_VERSION >= 1);
    assert!(!CAP_CLASSES.is_empty());

    let none = cap_class(CLASS_NONE).expect("CLASS_NONE must exist");
    assert_eq!(none.id, CLASS_NONE);
    assert!(!none.disclosing());

    let net = cap_class(CLASS_NET_OUT).expect("CLASS_NET_OUT must exist");
    assert_eq!(net.id, CLASS_NET_OUT);
    assert!(net.disclosing());
}

#[test]
fn unknown_class_id_falls_back_to_disclosing_unknown() {
    assert!(cap_class("nonexistent.cap.class").is_none());

    let resolved = resolve_cap_class("nonexistent.cap.class");
    assert_eq!(resolved, &UNKNOWN_CAP_CLASS);
    assert_eq!(resolved.id, CLASS_UNKNOWN);
    assert!(resolved.disclosing());
}

#[test]
fn chat_read_class_matches_direct_lookup_and_resolve() {
    let direct = cap_class(CLASS_CHAT_READ).expect("chat.read class must exist");
    let resolved = resolve_cap_class(CLASS_CHAT_READ);
    assert_eq!(direct, resolved);
    assert!(direct.disclosing());
    assert!(direct.message.is_some());
}
