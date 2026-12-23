//! Contract tests binding `WANTS_PROTOCOL.md` to `id_caps::cap_class`.
//!
//! Covers:
//! - `CAP_CLASS_TABLE_VERSION == 3` and exact 31-entry `CAP_CLASSES` table
//!   uniqueness, ordering, and non-empty disclosure messages
//! - `CapClass::disclosing()` invariant: `CLASS_NONE` (`"cap.none"`) is the
//!   sole messageless class; all other 30 classes (including `CLASS_UNKNOWN`)
//!   are disclosing with non-empty client-side sentences
//! - `cap_class(id)` vs fail-closed `resolve_cap_class(id)` semantics
//! - Complete coverage of `PRODUCTION_CATALOG_ENTRIES`: every production
//!   provider maps to a known non-`unknown` class in `CAP_CLASSES`, and
//!   `PROVIDER_REGISTRY.class_for_name(name)` matches `entry.cap_class()`
//! - Fail-closed behavior for unregistered capability names, wildcards, and
//!   `UNKNOWN_CAP_USAGE_KEY` (`"<unknown>"`)
//! - `proptest!` invariants over arbitrary unknown class IDs and capability names

use std::collections::BTreeSet;

use id_caps::cap_class::{
    CAP_CLASS_TABLE_VERSION, CAP_CLASSES, CLASS_APP_IPC, CLASS_CHAT_READ, CLASS_CHAT_WRITE,
    CLASS_DEVICE_CLIPBOARD_READ, CLASS_DEVICE_CLIPBOARD_WRITE, CLASS_DEVICE_FORM,
    CLASS_DEVICE_KEYBOARD, CLASS_DEVICE_LOCATION, CLASS_DEVICE_MICROPHONE,
    CLASS_DEVICE_MICROPHONE_CAPTURE, CLASS_DEVICE_NOTIFY, CLASS_DEVICE_SCREEN,
    CLASS_DEVICE_SPEAKER, CLASS_EXEC_PYTHON, CLASS_FS_READ_ARBITRARY, CLASS_FS_READ_SELECTED,
    CLASS_FS_SANDBOX, CLASS_LAYOUT_BACKGROUND, CLASS_LAYOUT_INTEGRATE, CLASS_LAYOUT_PAGE,
    CLASS_LAYOUT_PAGES, CLASS_NET_OUT, CLASS_NONE, CLASS_STREAM_WRITE, CLASS_UNKNOWN,
    CLASS_WORLD_NOTIFY, CLASS_WORLD_PORTAL, CLASS_WORLD_PRESENCE, CLASS_WORLD_RECORDS,
    CLASS_WORLD_SCHEDULE, CLASS_WORLD_STORAGE, UNKNOWN_CAP_CLASS, cap_class, resolve_cap_class,
};
use id_caps::world_caps::{PRODUCTION_CATALOG_ENTRIES, PROVIDER_REGISTRY, UNKNOWN_CAP_USAGE_KEY};
use proptest::prelude::*;

const ALL_CLASS_IDS: &[&str] = &[
    CLASS_NONE,
    CLASS_WORLD_PRESENCE,
    CLASS_CHAT_READ,
    CLASS_CHAT_WRITE,
    CLASS_WORLD_RECORDS,
    CLASS_WORLD_SCHEDULE,
    CLASS_DEVICE_SCREEN,
    CLASS_DEVICE_KEYBOARD,
    CLASS_DEVICE_LOCATION,
    CLASS_WORLD_STORAGE,
    CLASS_WORLD_NOTIFY,
    CLASS_DEVICE_FORM,
    CLASS_DEVICE_MICROPHONE,
    CLASS_DEVICE_MICROPHONE_CAPTURE,
    CLASS_DEVICE_SPEAKER,
    CLASS_FS_READ_SELECTED,
    CLASS_DEVICE_NOTIFY,
    CLASS_LAYOUT_PAGE,
    CLASS_LAYOUT_PAGES,
    CLASS_LAYOUT_BACKGROUND,
    CLASS_LAYOUT_INTEGRATE,
    CLASS_EXEC_PYTHON,
    CLASS_APP_IPC,
    CLASS_WORLD_PORTAL,
    CLASS_STREAM_WRITE,
    CLASS_DEVICE_CLIPBOARD_READ,
    CLASS_DEVICE_CLIPBOARD_WRITE,
    CLASS_FS_SANDBOX,
    CLASS_FS_READ_ARBITRARY,
    CLASS_NET_OUT,
    CLASS_UNKNOWN,
];

#[test]
fn cap_class_table_version_ids_uniqueness_and_disclosing_contract() {
    assert_eq!(CAP_CLASS_TABLE_VERSION, 3);
    assert_eq!(CAP_CLASSES.len(), ALL_CLASS_IDS.len());

    let table_ids: Vec<&str> = CAP_CLASSES.iter().map(|entry| entry.id).collect();
    assert_eq!(table_ids, ALL_CLASS_IDS);

    let unique_ids: BTreeSet<&str> = table_ids.iter().copied().collect();
    assert_eq!(unique_ids.len(), CAP_CLASSES.len());

    // Only CLASS_NONE is messageless; every other class discloses with a non-empty sentence.
    for entry in CAP_CLASSES {
        if entry.id == CLASS_NONE {
            assert!(!entry.disclosing());
            assert_eq!(entry.message, None);
        } else {
            assert!(entry.disclosing(), "class {} must disclose", entry.id);
            assert!(
                entry.message.is_some_and(|msg| !msg.trim().is_empty()),
                "class {} must carry a non-empty disclosure message",
                entry.id
            );
        }
        assert_eq!(cap_class(entry.id), Some(entry));
        assert_eq!(resolve_cap_class(entry.id), entry);
    }

    // UNKNOWN_CAP_CLASS is the terminal entry, non-reserved, and disclosing.
    assert_eq!(CAP_CLASSES.last(), Some(&UNKNOWN_CAP_CLASS));
    assert_eq!(UNKNOWN_CAP_CLASS.id, CLASS_UNKNOWN);
    assert!(!UNKNOWN_CAP_CLASS.reserved);
    assert!(UNKNOWN_CAP_CLASS.disclosing());
}

#[test]
fn every_production_provider_maps_to_known_non_unknown_class() {
    assert!(!PRODUCTION_CATALOG_ENTRIES.is_empty());

    for entry in PRODUCTION_CATALOG_ENTRIES {
        let lookup = cap_class(entry.class);
        assert!(
            lookup.is_some(),
            "production provider {} names unknown class {}",
            entry.name,
            entry.class
        );
        assert_ne!(
            entry.class, CLASS_UNKNOWN,
            "production provider {} must not carry CLASS_UNKNOWN",
            entry.name
        );
        assert_eq!(entry.cap_class().id, entry.class, "{}", entry.name);
        assert_eq!(
            PROVIDER_REGISTRY.class_for_name(entry.name),
            entry.cap_class(),
            "{}",
            entry.name
        );
    }

    // Spot-check key protocol classes and sensor-like/reserved slots.
    assert_eq!(
        PROVIDER_REGISTRY.class_for_name("time.now").id,
        CLASS_NONE
    );
    assert!(!PROVIDER_REGISTRY.class_for_name("time.now").disclosing());

    assert_eq!(
        PROVIDER_REGISTRY.class_for_name("http.fetch").id,
        CLASS_NET_OUT
    );
    assert_eq!(
        PROVIDER_REGISTRY.class_for_name("ws.connect").id,
        CLASS_NET_OUT
    );
    assert_eq!(
        PROVIDER_REGISTRY.class_for_name("fs.sandbox.read").id,
        CLASS_FS_SANDBOX
    );
    assert_eq!(
        PROVIDER_REGISTRY.class_for_name("fs.sandbox.write").id,
        CLASS_FS_SANDBOX
    );
    assert_eq!(
        PROVIDER_REGISTRY
            .class_for_name("layout.inspect.background")
            .id,
        CLASS_LAYOUT_BACKGROUND
    );
    assert_eq!(
        PROVIDER_REGISTRY.class_for_name("portal.send").id,
        CLASS_WORLD_PORTAL
    );
}

#[test]
fn fail_closed_resolution_for_unregistered_names_and_special_tokens() {
    for sentinel in [
        "",
        "*",
        UNKNOWN_CAP_USAGE_KEY,
        "unknown",
        "cap.none",
        "future.unregistered.capability",
        "http.fetch.extra",
    ] {
        let resolved = PROVIDER_REGISTRY.class_for_name(sentinel);
        assert_eq!(resolved, &UNKNOWN_CAP_CLASS, "name={sentinel:?}");
        assert!(resolved.disclosing(), "name={sentinel:?}");
    }

    for unknown_class_id in ["", "*", "net.out.v2", "fs.arbitrary", "future.class"] {
        assert_eq!(cap_class(unknown_class_id), None);
        assert_eq!(resolve_cap_class(unknown_class_id), &UNKNOWN_CAP_CLASS);
    }
}

proptest! {
    #[test]
    fn prop_unknown_class_ids_always_fail_closed_to_unknown_cap_class(
        id in "[a-z][a-z0-9._-]{0,31}"
    ) {
        let known = ALL_CLASS_IDS.contains(&id.as_str());
        if known {
            let found = cap_class(&id);
            prop_assert!(found.is_some());
            prop_assert_eq!(resolve_cap_class(&id).id, id.as_str());
        } else {
            prop_assert_eq!(cap_class(&id), None);
            prop_assert_eq!(resolve_cap_class(&id), &UNKNOWN_CAP_CLASS);
            prop_assert!(resolve_cap_class(&id).disclosing());
        }
    }

    #[test]
    fn prop_unregistered_provider_names_always_resolve_to_unknown_cap_class(
        name in "[a-z][a-z0-9._-]{0,31}"
    ) {
        if PROVIDER_REGISTRY.get(&name).is_none() {
            let resolved = PROVIDER_REGISTRY.class_for_name(&name);
            prop_assert_eq!(resolved, &UNKNOWN_CAP_CLASS);
            prop_assert!(resolved.disclosing());
        }
    }
}
