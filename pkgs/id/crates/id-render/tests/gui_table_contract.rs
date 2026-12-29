#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_render::gui_table::{DEFAULT_STATES, STATE_SETS, state_set};

#[test]
fn gui_table_state_sets_match_table_and_fallback_to_default() {
    assert_eq!(DEFAULT_STATES, &["default"]);
    assert!(!STATE_SETS.is_empty());

    for &(kind, expected) in STATE_SETS {
        assert_eq!(state_set(kind), expected);
        assert!(expected.contains(&"default"));
    }

    assert_eq!(state_set("unregistered-custom-kind"), DEFAULT_STATES);
}
