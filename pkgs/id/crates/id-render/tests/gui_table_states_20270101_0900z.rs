//! Integration tests for `id_render::gui_table` custom-GUI interaction state sets.
//!
//! Refs #5853, #5855, #5850.

use std::collections::BTreeSet;

use id_render::gui_table::{
    DEFAULT_STATES, STATE_SETS, is_interactive_kind, missing_states, state_set,
};

#[test]
fn interactive_kinds_have_exact_expected_state_sets() {
    assert_eq!(DEFAULT_STATES, &["default"]);
    assert_eq!(STATE_SETS.len(), 7);

    let five_states = &["default", "hover", "focus", "active", "disabled"];
    let six_states = &["default", "hover", "focus", "active", "disabled", "error"];
    let embed_states = &["default", "focus", "disabled"];

    let expected: [(&str, &[&str]); 7] = [
        ("button", five_states),
        ("field", six_states),
        ("link", five_states),
        ("tab", five_states),
        ("menu-item", five_states),
        ("preference", six_states),
        ("embed-slot", embed_states),
    ];

    let mut seen_kinds = BTreeSet::new();
    for (kind, expected_states) in expected {
        assert!(seen_kinds.insert(kind));
        assert!(is_interactive_kind(kind));
        assert_eq!(state_set(kind), expected_states);
    }

    for (kind, states) in STATE_SETS {
        assert!(states.contains(&"default"));
        let mut seen_states = BTreeSet::new();
        for state in *states {
            assert!(seen_states.insert(*state), "duplicate state in {kind}");
        }
    }
}

#[test]
fn non_interactive_and_unknown_kinds_fall_back_to_default_states() {
    for kind in [
        "code",
        "pre",
        "divider",
        "panel",
        "split",
        "status-bar",
        "text",
        "card",
        "heading",
        "unknown-kind",
        "",
    ] {
        assert!(
            !is_interactive_kind(kind),
            "{kind} should not be interactive"
        );
        assert_eq!(state_set(kind), DEFAULT_STATES);
    }
}

#[test]
fn missing_states_preserves_table_order_and_ignores_extra_states() {
    assert_eq!(
        missing_states("field", &["default", "focus"]),
        vec!["hover", "active", "disabled", "error"]
    );
    assert_eq!(
        missing_states("preference", &["error", "default", "custom-extra"]),
        vec!["hover", "focus", "active", "disabled"]
    );
    assert_eq!(
        missing_states("embed-slot", &["hover", "active"]),
        vec!["default", "focus", "disabled"]
    );
    assert!(missing_states("embed-slot", &["disabled", "default", "focus"]).is_empty());
    assert!(
        missing_states(
            "button",
            &["default", "hover", "focus", "active", "disabled", "extra"]
        )
        .is_empty()
    );
    assert_eq!(missing_states("panel", &[]), vec!["default"]);
    assert!(missing_states("panel", &["default"]).is_empty());
}
