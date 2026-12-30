#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Property-based tests for `cap_class` and `mcp_gateway` (`id-caps`, 183240z).
//! Refs #4403, #25105.

use std::collections::BTreeSet;

use id_caps::cap_class::{
    CAP_CLASS_TABLE_VERSION, CAP_CLASSES, CLASS_NONE, CLASS_UNKNOWN, UNKNOWN_CAP_CLASS, cap_class,
    is_known_cap_class, resolve_cap_class,
};
use id_caps::mcp_gateway::{
    ATTACH_TOOL, DETACH_TOOL, NAV_TOOL, PROTOCOL_VERSIONS, STATUS_TOOL, alias_for,
};
use proptest::prelude::*;

proptest! {
    #[test]
    fn cap_class_table_and_resolution_invariants(
        idx in 0usize..1000usize,
        unknown_id in "zz_unknown_[a-z0-9]{1,12}",
    ) {
        prop_assert_eq!(CAP_CLASS_TABLE_VERSION, 3);
        prop_assert!(!CAP_CLASSES.is_empty());

        // Every entry in CAP_CLASSES has a unique id and resolves to itself.
        let mut ids = BTreeSet::new();
        for entry in CAP_CLASSES {
            prop_assert!(ids.insert(entry.id));
            prop_assert!(is_known_cap_class(entry.id));
            let found = cap_class(entry.id).unwrap();
            prop_assert_eq!(found.id, entry.id);
            prop_assert_eq!(resolve_cap_class(entry.id).id, entry.id);
            prop_assert_eq!(found.is_none(), found.id == CLASS_NONE);
            prop_assert_eq!(found.is_unknown(), found.id == CLASS_UNKNOWN);
        }

        let sample = &CAP_CLASSES[idx % CAP_CLASSES.len()];
        prop_assert_eq!(sample.disclosing(), sample.message.is_some());

        // Unknown class IDs fail closed to UNKNOWN_CAP_CLASS.
        prop_assert!(!is_known_cap_class(&unknown_id));
        prop_assert_eq!(cap_class(&unknown_id), None);
        let resolved = resolve_cap_class(&unknown_id);
        prop_assert_eq!(resolved.id, UNKNOWN_CAP_CLASS.id);
        prop_assert!(resolved.is_unknown());
        prop_assert!(resolved.disclosing());
    }

    #[test]
    fn mcp_gateway_alias_for_sanitization_and_determinism(
        raw in ".*{0,80}",
        seg in "[a-zA-Z0-9]{1,16}",
        prefix in "[a-z]{1,8}",
    ) {
        // alias_for is always non-empty, ASCII lowercase alphanumeric or '_', and bounded.
        let a1 = alias_for(&raw);
        let a2 = alias_for(&raw);
        prop_assert_eq!(&a1, &a2);
        prop_assert!(!a1.is_empty());
        prop_assert!(a1.len() <= 32);
        prop_assert!(a1.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_'));
        prop_assert!(!a1.trim_matches('_').is_empty());

        // Trailing slashes do not change the derived alias for a slash-delimited target.
        let path_a = format!("{prefix}/{seg}");
        let path_b = format!("{prefix}/{seg}///");
        prop_assert_eq!(alias_for(&path_a), alias_for(&path_b));
        prop_assert_eq!(alias_for(&path_a), seg.to_ascii_lowercase());

        // Punctuation-only inputs fall back to "mcp".
        prop_assert_eq!(alias_for("///:::___"), "mcp");

        // Built-in tool names and protocol versions are non-empty and distinct.
        let builtins = BTreeSet::from([ATTACH_TOOL, DETACH_TOOL, STATUS_TOOL, NAV_TOOL]);
        prop_assert_eq!(builtins.len(), 4);
        prop_assert!(!PROTOCOL_VERSIONS.is_empty());
    }
}
