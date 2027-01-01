//! Contract tests for `id_render::gui_table` covering the #5853 §2.3
//! per-kind interaction state-set table, non-interactive fallback resolution,
//! and table-ordered `missing_states` coverage checks.
//!
//! Refs #5853, Refs #5855.

use std::collections::BTreeSet;

use id_render::gui_table::{
    DEFAULT_STATES, STATE_SETS, is_interactive_kind, missing_states, state_set,
};

#[test]
fn interactive_state_sets_match_5853_contract_and_have_no_duplicates() {
    assert_eq!(DEFAULT_STATES, &["default"]);
    assert_eq!(STATE_SETS.len(), 7);

    let mut kinds = BTreeSet::new();
    for (kind, states) in STATE_SETS {
        assert!(kinds.insert(*kind));
        assert!(is_interactive_kind(kind));
        assert_eq!(state_set(kind), *states);
        assert_eq!(states.first().copied(), Some("default"));
        let unique: BTreeSet<&str> = states.iter().copied().collect();
        assert_eq!(unique.len(), states.len());
    }

    // Validation-bearing kinds include error; embed-slot carries lifecycle subset.
    assert_eq!(
        state_set("field"),
        &["default", "hover", "focus", "active", "disabled", "error"]
    );
    assert_eq!(
        state_set("preference"),
        &["default", "hover", "focus", "active", "disabled", "error"]
    );
    assert_eq!(state_set("embed-slot"), &["default", "focus", "disabled"]);
    for five_state in ["button", "link", "tab", "menu-item"] {
        assert_eq!(
            state_set(five_state),
            &["default", "hover", "focus", "active", "disabled"]
        );
    }
}

#[test]
fn non_interactive_and_unknown_kinds_resolve_to_default_states() {
    for kind in [
        "code",
        "pre",
        "divider",
        "panel",
        "split",
        "status-bar",
        "text",
        "card",
        "",
        "unknown-kind",
    ] {
        assert!(!is_interactive_kind(kind));
        assert_eq!(state_set(kind), DEFAULT_STATES);
    }
}

#[test]
fn missing_states_preserves_table_order_and_ignores_extra_or_duplicate_entries() {
    assert_eq!(
        missing_states(
            "preference",
            &["error", "default", "default", "custom-extra"]
        ),
        vec!["hover", "focus", "active", "disabled"]
    );
    assert_eq!(
        missing_states("embed-slot", &["disabled"]),
        vec!["default", "focus"]
    );
    assert!(missing_states("embed-slot", &["disabled", "default", "focus"]).is_empty());
    assert_eq!(missing_states("status-bar", &[]), vec!["default"]);
    assert!(missing_states("status-bar", &["default", "hover"]).is_empty());
}
