#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Integration tests for `id_render::gui_table` (Refs #10192).

use id_render::gui_table::{DEFAULT_STATES, STATE_SETS, state_set};

#[test]
fn gui_table_button_and_field_carry_full_interactive_state_sets() {
    let btn = state_set("button");
    assert!(btn.contains(&"default"));
    assert!(btn.contains(&"hover"));
    assert!(btn.contains(&"focus"));
    assert!(btn.contains(&"active"));
    assert!(btn.contains(&"disabled"));

    let field = state_set("field");
    assert!(field.contains(&"error"));
    assert_eq!(field.len(), 6);
}

#[test]
fn gui_table_non_interactive_kinds_fall_back_to_default_states() {
    assert_eq!(DEFAULT_STATES, &["default"]);
    assert_eq!(state_set("page"), DEFAULT_STATES);
    assert_eq!(state_set("text"), DEFAULT_STATES);
}

#[test]
fn gui_table_state_sets_entries_all_include_default() {
    assert!(!STATE_SETS.is_empty());
    for (_, states) in STATE_SETS {
        assert!(states.contains(&"default"));
    }
}
