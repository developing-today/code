#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_caps::cap_class::{
    CAP_CLASSES, CAP_CLASS_TABLE_VERSION, CLASS_CHAT_READ, CLASS_CHAT_WRITE,
    CLASS_DEVICE_LOCATION, CLASS_EXEC_PYTHON, CLASS_NONE, CLASS_UNKNOWN, UNKNOWN_CAP_CLASS,
    cap_class, resolve_cap_class,
};

#[test]
fn table_version_and_known_classes_lookup() {
    assert_eq!(CAP_CLASS_TABLE_VERSION, 3);
    assert!(!CAP_CLASSES.is_empty());

    let none = cap_class(CLASS_NONE).unwrap();
    assert!(!none.disclosing());

    for id in [
        CLASS_CHAT_READ,
        CLASS_CHAT_WRITE,
        CLASS_DEVICE_LOCATION,
        CLASS_EXEC_PYTHON,
    ] {
        let entry = cap_class(id).unwrap();
        assert_eq!(entry.id, id);
        assert!(entry.disclosing());
    }
}

#[test]
fn resolve_cap_class_fails_closed_to_unknown() {
    assert_eq!(cap_class("not.a.real.class"), None);
    let resolved = resolve_cap_class("not.a.real.class");
    assert_eq!(resolved.id, CLASS_UNKNOWN);
    assert_eq!(resolved.id, UNKNOWN_CAP_CLASS.id);
    assert!(resolved.disclosing());
}

#[test]
fn cap_classes_have_unique_ids() {
    let mut ids = std::collections::BTreeSet::new();
    for entry in CAP_CLASSES {
        assert!(ids.insert(entry.id), "duplicate cap class id: {}", entry.id);
    }
}
