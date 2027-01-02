//! Contract tests for `id_render::gui_table` (Refs #5853).
//!
//! Verifies #5853 §2.3 custom-GUI interaction state sets, interactive vs.
//! non-interactive kind partitioning, `state_set` fallback to `DEFAULT_STATES`,
//! and `missing_states` table-order reporting.

use std::collections::BTreeSet;

use id_render::gui_table::{
    DEFAULT_STATES, STATE_SETS, is_interactive_kind, missing_states, state_set,
};

#[test]
fn interactive_state_sets_are_unique_non_empty_and_start_with_default() {
    assert_eq!(DEFAULT_STATES, &["default"]);
    assert_eq!(STATE_SETS.len(), 7);

    let mut seen_kinds = BTreeSet::new();
    for (kind, states) in STATE_SETS {
        assert!(seen_kinds.insert(*kind));
        assert!(is_interactive_kind(kind));
        assert_eq!(state_set(kind), *states);
        assert_eq!(states.first(), Some(&"default"));

        let mut seen_states = BTreeSet::new();
        for state in *states {
            assert!(!state.is_empty());
            assert!(seen_states.insert(*state));
        }
    }
}

#[test]
fn validation_and_embed_lifecycle_states_match_spec() {
    for kind in ["field", "preference"] {
        let states = state_set(kind);
        assert_eq!(
            states,
            &["default", "hover", "focus", "active", "disabled", "error"]
        );
    }

    for kind in ["button", "link", "tab", "menu-item"] {
        let states = state_set(kind);
        assert_eq!(
            states,
            &["default", "hover", "focus", "active", "disabled"]
        );
    }

    assert_eq!(
        state_set("embed-slot"),
        &["default", "focus", "disabled"]
    );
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
        "heading",
        "text",
        "page",
        "section",
        "unknown-custom-kind",
    ] {
        assert!(!is_interactive_kind(kind));
        assert_eq!(state_set(kind), DEFAULT_STATES);
    }
}

#[test]
fn missing_states_preserves_table_order_and_ignores_extra_or_duplicate_entries() {
    assert_eq!(
        missing_states("field", &["error", "default"]),
        vec!["hover", "focus", "active", "disabled"]
    );
    assert_eq!(
        missing_states("embed-slot", &["focus", "focus", "extra-state"]),
        vec!["default", "disabled"]
    );
    assert!(
        missing_states(
            "preference",
            &["error", "disabled", "active", "focus", "hover", "default", "extra"]
        )
        .is_empty()
    );
    assert_eq!(missing_states("status-bar", &[]), vec!["default"]);
    assert!(missing_states("status-bar", &["default", "hover"]).is_empty());
}
